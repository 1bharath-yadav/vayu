package dev.vayu.bubble

import android.app.RemoteInput
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Receives ONLY the 6-digit Wireless Debugging code from the notification inline reply. */
class AdbPairReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val code = RemoteInput.getResultsFromIntent(intent)
            ?.getCharSequence(SelfAdbPairManager.KEY_PAIR_CODE)
            ?.toString()
            ?.filter { it.isDigit() }
            .orEmpty()

        val prefs = context.getSharedPreferences(MainActivity.PREFS, Context.MODE_PRIVATE)
        val pairPort = prefs.getInt(SelfAdbPairManager.PREF_PAIR_PORT, 0)
        val connectPort = prefs.getInt(SelfAdbPairManager.PREF_CONNECT_PORT, 0)
        SelfAdbPairManager.stop(context)

        if (code.length != 6) {
            SelfAdbPairManager.postNotification(
                context,
                "Invalid code",
                "Enter the 6-digit code from Wireless debugging",
            )
            return
        }
        if (pairPort <= 0) {
            SelfAdbPairManager.postStatus(
                context,
                "Pairing port not found",
                "Tap Setup again while Pair device dialog is open",
            )
            return
        }

        val cp = if (connectPort > 0) connectPort.toString() else ""
        SelfAdbPairManager.postStatus(
            context,
            "Pairing on :$pairPort…",
            if (cp.isNotEmpty()) "Connecting :$cp → pinning :5555" else "Check Termux to finish pinning :5555",
        )
        SelfAdbHelper.pairAndPin(context, pairPort.toString(), code, cp)
    }
}
