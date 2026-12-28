package dev.vayu.bubble

import android.app.Activity
import android.app.Application
import android.os.Bundle

/** Calls `GpuHealthGuard` + `VayuAndroidBridge.init(this)` before `RuneActivity` runs `android_start()`. */
class VayuApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        GpuHealthGuard.applyBeforeNativeLoad(this)
        LocalBridgeServer.ensureStarted(this)
        VayuAndroidBridge.init(this)
        registerActivityLifecycleCallbacks(object : ActivityLifecycleCallbacks {
            override fun onActivityResumed(activity: Activity) {
                if (activity.javaClass.name == "dev.rune.RuneActivity") {
                    GpuHealthGuard.onRuneResumed()
                    VayuAndroidBridge.setActivity(activity)
                    VayuAndroidBridge.forwardDeepLink(activity)
                    VayuAndroidBridge.maybeAutoStartBubble(activity)
                }
            }
            override fun onActivityPaused(activity: Activity) {
                if (activity.javaClass.name == "dev.rune.RuneActivity") {
                    GpuHealthGuard.onRunePaused()
                }
            }
            override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) {}
            override fun onActivityStarted(activity: Activity) {}
            override fun onActivityStopped(activity: Activity) {}
            override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) {}
            override fun onActivityDestroyed(activity: Activity) {
                VayuAndroidBridge.clearActivity(activity)
            }
        })
    }
}
