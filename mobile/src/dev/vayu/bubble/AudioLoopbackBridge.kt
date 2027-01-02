package dev.vayu.bubble

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import java.net.Socket
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioRecord
import android.media.AudioTrack
import android.media.MediaRecorder
import android.media.audiofx.AcousticEchoCanceler
import android.media.audiofx.NoiseSuppressor
import android.os.Build
import java.io.DataInputStream
import java.io.EOFException
import java.io.OutputStream
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.log10
import kotlin.math.sqrt

/**
 * Raw framed PCM16 duplex bridge over bearer-authenticated loopback `127.0.0.1:7880/audio` (HTTP 101 upgrade).
 *
 * Frame layout (little-endian): `[1-byte type][4-byte u32 length][payload]`
 * - `0x01` MIC_PCM16 (Android -> Rust): 16 kHz mono signed 16-bit LE
 * - `0x02` SPK_PCM16 (Rust -> Android): 24 kHz mono signed 16-bit LE
 * - `0x03` FLUSH     (Rust -> Android): len=0; immediately pauses, flushes, and resumes AudioTrack
 * - `0x04` MUTE      (Rust -> Android): len=1; 0=unmuted, 1=muted
 * - `0x05` STOP      (Rust -> Android): len=0; closes session cleanly
 */
class AudioLoopbackBridge private constructor(
    private val socket: Socket,
    private val outStream: OutputStream,
    private val record: AudioRecord,
    private val track: AudioTrack,
    private val aec: AcousticEchoCanceler?,
    private val ns: NoiseSuppressor?,
) {
    companion object {
        const val INPUT_RATE = 16_000
        const val OUTPUT_RATE = 24_000
        private const val MIC_CHUNK_BYTES = 1_024 // 32 ms @ 16 kHz mono PCM16
        private const val MAX_FRAME_LEN = 256 * 1024

        private const val FRAME_MIC_PCM16: Byte = 0x01
        private const val FRAME_SPK_PCM16: Byte = 0x02
        private const val FRAME_FLUSH: Byte = 0x03
        private const val FRAME_MUTE: Byte = 0x04
        private const val FRAME_STOP: Byte = 0x05

        private val activeSession = AtomicReference<AudioLoopbackBridge?>(null)

        fun stopActive() {
            activeSession.getAndSet(null)?.close()
        }

        fun handleUpgrade(context: Context, sock: Socket, fullPath: String) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M &&
                context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED
            ) {
                writeHttpError(sock, "503 Service Unavailable", """{"ok":false,"error":"RECORD_AUDIO permission not granted"}""")
                runCatching { sock.close() }
                return
            }

            // Replace any lingering duplex session so AudioRecord never hits resource contention.
            stopActive()

            val mode = fullPath.substringAfter("mode=", "half_duplex").substringBefore('&')
            val useAec = mode == "full_duplex"
            val audioSource = if (useAec) {
                MediaRecorder.AudioSource.VOICE_COMMUNICATION
            } else {
                MediaRecorder.AudioSource.MIC
            }

            val minIn = AudioRecord.getMinBufferSize(
                INPUT_RATE,
                AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT,
            ).coerceAtLeast(MIC_CHUNK_BYTES * 2)
            val inBufBytes = maxOf(minIn, INPUT_RATE * 2 / 10) // >= 100 ms ring

            val record = try {
                AudioRecord(
                    audioSource,
                    INPUT_RATE,
                    AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT,
                    inBufBytes,
                )
            } catch (e: Exception) {
                writeHttpError(sock, "503 Service Unavailable", """{"ok":false,"error":"AudioRecord init failed: ${e.message}"}""")
                runCatching { sock.close() }
                return
            }

            if (record.state != AudioRecord.STATE_INITIALIZED) {
                runCatching { record.release() }
                writeHttpError(sock, "503 Service Unavailable", """{"ok":false,"error":"AudioRecord failed to initialize"}""")
                runCatching { sock.close() }
                return
            }

            val aec = if (useAec && AcousticEchoCanceler.isAvailable()) {
                runCatching {
                    AcousticEchoCanceler.create(record.audioSessionId)?.apply { enabled = true }
                }.getOrNull()
            } else {
                null
            }
            val ns = if (NoiseSuppressor.isAvailable()) {
                runCatching {
                    NoiseSuppressor.create(record.audioSessionId)?.apply { enabled = true }
                }.getOrNull()
            } else {
                null
            }

            val minOut = AudioTrack.getMinBufferSize(
                OUTPUT_RATE,
                AudioFormat.CHANNEL_OUT_MONO,
                AudioFormat.ENCODING_PCM_16BIT,
            ).coerceAtLeast(2_048)
            val outBufBytes = maxOf(minOut, OUTPUT_RATE * 2 / 5) // >= 400 ms buffer

            val track = try {
                val attrs = AudioAttributes.Builder()
                    // Android hardware AEC only cancels playback routed as USAGE_VOICE_COMMUNICATION.
                    .setUsage(
                        if (useAec) AudioAttributes.USAGE_VOICE_COMMUNICATION
                        else AudioAttributes.USAGE_MEDIA
                    )
                    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                    .build()
                val fmt = AudioFormat.Builder()
                    .setSampleRate(OUTPUT_RATE)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .build()
                AudioTrack.Builder()
                    .setAudioAttributes(attrs)
                    .setAudioFormat(fmt)
                    .setSessionId(if (useAec) record.audioSessionId else AudioManager.AUDIO_SESSION_ID_GENERATE)
                    .setBufferSizeInBytes(outBufBytes)
                    .setTransferMode(AudioTrack.MODE_STREAM)
                    .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                    .build()
            } catch (e: Exception) {
                runCatching { aec?.release() }
                runCatching { ns?.release() }
                runCatching { record.release() }
                writeHttpError(sock, "503 Service Unavailable", """{"ok":false,"error":"AudioTrack init failed: ${e.message}"}""")
                runCatching { sock.close() }
                return
            }

            try {
                sock.soTimeout = 0
                val out = sock.getOutputStream()
                val aecHeader = if (aec != null) "1" else "0"
                val resp = "HTTP/1.1 101 Switching Protocols\r\n" +
                    "Connection: upgrade\r\n" +
                    "Upgrade: vayu-audio\r\n" +
                    "X-Vayu-Audio: pcm16-v1\r\n" +
                    "X-Vayu-Aec: $aecHeader\r\n\r\n"
                out.write(resp.toByteArray(Charsets.US_ASCII))
                out.flush()

                val session = AudioLoopbackBridge(sock, out, record, track, aec, ns)
                activeSession.set(session)
                session.run()
            } catch (_: Exception) {
                runCatching { aec?.release() }
                runCatching { ns?.release() }
                runCatching { record.release() }
                runCatching { track.release() }
                runCatching { sock.close() }
            }
        }

        private fun writeHttpError(sock: Socket, status: String, jsonBody: String) {
            runCatching {
                val bytes = jsonBody.toByteArray(Charsets.UTF_8)
                val head = "HTTP/1.1 $status\r\nContent-Type: application/json\r\nContent-Length: ${bytes.size}\r\nConnection: close\r\n\r\n"
                val out = sock.getOutputStream()
                out.write(head.toByteArray(Charsets.US_ASCII))
                out.write(bytes)
                out.flush()
            }
        }
    }

    private val running = AtomicBoolean(true)
    private val muted = AtomicBoolean(false)
    private val closed = AtomicBoolean(false)
    private val lastRmsEmitMs = AtomicLong(0L)
    private val trackLock = Any()
    private val writeLock = Any()

    private fun emitPcmRms(buf: ByteArray, len: Int) {
        if (len < 2) return
        val now = System.currentTimeMillis()
        val prev = lastRmsEmitMs.get()
        if (now - prev < 45L || !lastRmsEmitMs.compareAndSet(prev, now)) return
        val samples = len / 2
        var sumSq = 0.0
        var i = 0
        while (i + 1 < len) {
            val s = (buf[i].toInt() and 0xFF) or (buf[i + 1].toInt() shl 8)
            val norm = s.toShort().toDouble() / 32768.0
            sumSq += norm * norm
            i += 2
        }
        val rms = sqrt(sumSq / samples).coerceAtLeast(1e-4)
        val dbfs = 20.0 * log10(rms)
        // Map PCM16 dBFS [-52..-8] into SpeechRecognizer's [-2..10] scale expected by UI `voice_rms`.
        val pseudoDb = (((dbfs + 52.0) / 44.0) * 12.0 - 2.0).coerceIn(-2.0, 10.0)
        VayuAndroidBridge.emitEvent("voice_rms", """{"db":$pseudoDb}""")
    }

    private fun run() {
        val captureThread = Thread({ captureLoop() }, "vayu-audio-cap").apply { isDaemon = true }
        try {
            track.play()
            record.startRecording()
            captureThread.start()
            playbackLoop()
        } catch (_: Exception) {
            // Peer closed or audio device error; clean teardown in finally.
        } finally {
            close()
            runCatching { captureThread.join(250) }
            activeSession.compareAndSet(this, null)
        }
    }

    private fun captureLoop() {
        val buf = ByteArray(MIC_CHUNK_BYTES)
        while (running.get()) {
            val n = try {
                record.read(buf, 0, buf.size)
            } catch (_: Exception) {
                break
            }
            if (n <= 0) {
                if (n < 0) break
                continue
            }
            if (muted.get()) continue
            emitPcmRms(buf, n)
            if (!writeFrame(FRAME_MIC_PCM16, buf, n)) break
        }
        running.set(false)
    }

    private fun playbackLoop() {
        val inp = DataInputStream(socket.getInputStream())
        val lenBuf = ByteArray(4)
        var scratch = ByteArray(4096)
        while (running.get()) {
            val frameType = try {
                inp.readByte()
            } catch (_: EOFException) {
                break
            }
            inp.readFully(lenBuf)
            val len = (lenBuf[0].toInt() and 0xFF) or
                ((lenBuf[1].toInt() and 0xFF) shl 8) or
                ((lenBuf[2].toInt() and 0xFF) shl 16) or
                ((lenBuf[3].toInt() and 0xFF) shl 24)
            if (len < 0 || len > MAX_FRAME_LEN) break
            if (len > scratch.size) scratch = ByteArray(len)
            if (len > 0) inp.readFully(scratch, 0, len)

            when (frameType) {
                FRAME_SPK_PCM16 -> {
                    if (len > 0) {
                        emitPcmRms(scratch, len)
                        synchronized(trackLock) {
                            if (running.get()) {
                                runCatching { track.write(scratch, 0, len) }
                            }
                        }
                    }
                }
                FRAME_FLUSH -> {
                    synchronized(trackLock) {
                        runCatching {
                            track.pause()
                            track.flush()
                            if (running.get()) track.play()
                        }
                    }
                }
                FRAME_MUTE -> {
                    if (len >= 1) muted.set(scratch[0].toInt() != 0)
                }
                FRAME_STOP -> break
            }
        }
        running.set(false)
    }

    private fun writeFrame(type: Byte, data: ByteArray, len: Int): Boolean {
        synchronized(writeLock) {
            return try {
                outStream.write(byteArrayOf(
                    type,
                    (len and 0xFF).toByte(),
                    ((len ushr 8) and 0xFF).toByte(),
                    ((len ushr 16) and 0xFF).toByte(),
                    ((len ushr 24) and 0xFF).toByte(),
                ))
                if (len > 0) outStream.write(data, 0, len)
                outStream.flush()
                true
            } catch (_: Exception) {
                false
            }
        }
    }

    fun close() {
        running.set(false)
        if (!closed.compareAndSet(false, true)) return
        runCatching { socket.close() }
        runCatching {
            record.stop()
            record.release()
        }
        runCatching { aec?.release() }
        runCatching { ns?.release() }
        synchronized(trackLock) {
            runCatching {
                track.pause()
                track.flush()
                track.stop()
                track.release()
            }
        }
    }
}
