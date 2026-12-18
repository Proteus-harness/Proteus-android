package dev.proteus.remote

import android.app.Application

/** Bind the process to Android's current DNS and connectivity services before
 * the first native endpoint is constructed. No connection is opened here. */
class ProteusApplication : Application() {
    // A single transport survives activity recreation and is shared with the
    // foreground service. Creating the process alone never reconnects.
    internal val link by lazy { DesktopLink(this) }

    override fun onCreate() {
        super.onCreate()
        NativeIroh.install(this)
    }
}
