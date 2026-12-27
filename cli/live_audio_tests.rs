    use super::*;

    #[test]
    fn resamples_48k_to_16k_and_24k_to_48k_and_44k() {
        let s48 = vec![0.5f32; 480];
        let s16 = resample_mono_f32(&s48, 48_000, 16_000);
        assert_eq!(s16.len(), 160);
        assert!((s16[0] - 0.5).abs() < 1e-5);

        let up48 = resample_mono_f32(&[0.0, 1.0, 0.0, -1.0], 24_000, 48_000);
        assert_eq!(up48.len(), 8);

        let s44 = resample_mono_f32(&vec![0.25f32; 441], 44_100, 16_000);
        assert_eq!(s44.len(), 160);

        let pcm = f32_to_pcm16_le(&[0.0, 0.5, -0.5]);
        let round = pcm16_le_to_f32(&pcm);
        assert!((round[1] - 0.5).abs() < 0.001);
        assert!((round[2] + 0.5).abs() < 0.001);
    }

    #[test]
    fn half_duplex_cooldown_resets_immediately_on_flush() {
        let gate = DuplexGate::new(false);
        assert!(!gate.should_gate_mic(1000));
        gate.note_playback_enqueued(24_000, 1000); // 1000 ms playback + 200 ms cooldown
        assert!(gate.should_gate_mic(1500));
        assert!(gate.should_gate_mic(2100));
        assert!(!gate.should_gate_mic(2201));

        // Explicit barge-in flush must clear cooldown immediately so interruption isn't clipped.
        gate.note_playback_enqueued(24_000, 3000);
        assert!(gate.should_gate_mic(3100));
        gate.request_flush();
        assert!(gate.flush_requested.load(Ordering::Acquire));
        assert!(!gate.should_gate_mic(3100));

        // Full-duplex stays open unless explicitly muted.
        let full = DuplexGate::new(true);
        full.note_playback_enqueued(24_000, 1000);
        assert!(!full.should_gate_mic(1100));
        full.mic_muted.store(true, Ordering::Relaxed);
        assert!(full.should_gate_mic(1100));
    }

    #[cfg(all(feature = "live-ws", not(target_os = "android")))]
    #[test]
    #[ignore = "opens real host audio devices via cpal/ALSA-PipeWire"]
    fn cpal_arch_duplex_smoke() {
        use cpal::traits::{DeviceTrait, HostTrait};
        let host = cpal::default_host();
        let in_dev = host.default_input_device().expect("default input device");
        let out_dev = host.default_output_device().expect("default output device");
        let in_cfg = in_dev.default_input_config().expect("default input config");
        let out_cfg = out_dev.default_output_config().expect("default output config");
        eprintln!(
            "cpal host={:?} in=({}Hz, {}ch, {:?}) out=({}Hz, {}ch, {:?})",
            host.id(),
            in_cfg.sample_rate(),
            in_cfg.channels(),
            in_cfg.sample_format(),
            out_cfg.sample_rate(),
            out_cfg.channels(),
            out_cfg.sample_format(),
        );

        let mut dev = CpalLiveAudio::open(true).expect("open full_duplex");
        let (tx, mut rx) = mpsc::channel(64);
        dev.start_capture(tx).expect("start_capture");
        // 200 ms of silent 24 kHz mono PCM16 LE.
        dev.enqueue_playback(&vec![0u8; 24_000 * 2 / 5]).expect("enqueue_playback");
        std::thread::sleep(std::time::Duration::from_millis(350));
        let mut chunks = 0usize;
        let mut bytes = 0usize;
        while let Ok(c) = rx.try_recv() {
            chunks += 1;
            bytes += c.pcm16k.len();
        }
        eprintln!("cpal captured chunks={chunks} pcm16k_bytes={bytes}");
        dev.flush_playback();
        std::thread::sleep(std::time::Duration::from_millis(120));
        dev.stop();
        assert!(chunks > 0, "expected at least 1 captured AudioChunk from default input");

        // Verify half-duplex reopen releases ALSA-PipeWire handles cleanly.
        let mut half = CpalLiveAudio::open(false).expect("reopen half_duplex");
        let (tx2, _rx2) = mpsc::channel(16);
        half.start_capture(tx2).expect("half start_capture");
        std::thread::sleep(std::time::Duration::from_millis(120));
        half.stop();
    }

    #[test]
    fn android_loopback_roundtrips_audio_flush_mute_and_barge_in_cooldown() {
        use std::io::Write;
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock loopback");
        let addr = listener.local_addr().unwrap().to_string();

        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept");
            let head = read_http_upgrade_head(&mut sock).expect("read upgrade head");
            assert!(head.starts_with("GET /audio?mode=half_duplex HTTP/1.1"), "head={head}");
            sock.write_all(b"HTTP/1.1 101 Switching Protocols\r\nX-Vayu-Audio: pcm16-v1\r\n\r\n")
                .expect("write 101");
            sock.flush().unwrap();

            // Send one loud 16 kHz PCM16 frame (512 samples = 1024 bytes).
            let tone = f32_to_pcm16_le(&vec![0.4f32; 512]);
            write_audio_frame(&mut sock, FRAME_MIC_PCM16, &tone).expect("send mic frame");

            let (t1, p1) = read_audio_frame(&mut sock).expect("read spk frame");
            let (t2, p2) = read_audio_frame(&mut sock).expect("read flush frame");
            let (t3, p3) = read_audio_frame(&mut sock).expect("read mute frame");
            let (t4, p4) = read_audio_frame(&mut sock).expect("read stop frame");
            (t1, p1, t2, p2, t3, p3, t4, p4)
        });

        let mut dev = AndroidLiveAudio::connect(&addr, false).expect("connect AndroidLiveAudio");
        let (tx, mut rx) = mpsc::channel(8);
        dev.start_capture(tx).expect("start_capture");

        let chunk = rx.blocking_recv().expect("receive mic chunk");
        assert_eq!(chunk.pcm16k.len(), 1024);
        assert!(chunk.level > 0.3, "expected audible dBFS level, got {}", chunk.level);

        let spk = vec![0x11u8; 480];
        dev.enqueue_playback(&spk).expect("enqueue_playback");
        assert!(dev.gate.should_gate_mic(now_ms()));

        // Flush must emit FRAME_FLUSH and clear half-duplex cooldown immediately.
        dev.flush_playback();
        assert!(!dev.gate.should_gate_mic(now_ms()));

        dev.set_mic_muted(true);
        assert!(dev.gate.mic_muted.load(Ordering::Relaxed));

        dev.stop();
        let (t1, p1, t2, p2, t3, p3, t4, p4) = server.join().expect("server thread");
        assert_eq!((t1, p1.len()), (FRAME_SPK_PCM16, 480));
        assert_eq!((t2, p2.len()), (FRAME_FLUSH, 0));
        assert_eq!((t3, p3), (FRAME_MUTE, vec![1]));
        assert_eq!((t4, p4.len()), (FRAME_STOP, 0));
    }

    #[test]
    fn android_loopback_surfaces_503_permission_error() {
        use std::io::Write;
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock 503");
        let addr = listener.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept");
            let _ = read_http_upgrade_head(&mut sock);
            let _ = sock.write_all(
                b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 2\r\n\r\n{}",
            );
        });
        let err = AndroidLiveAudio::connect(&addr, true).err().expect("expected 503 error");
        assert!(err.to_string().contains("503"), "unexpected err: {err}");
        server.join().unwrap();
    }
