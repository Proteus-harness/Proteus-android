package dev.proteus.remote

import android.app.Application

/** Bind the process to Android's current DNS and connectivity services before
 * the first native endpoint is constructed. No connection is opened here. */
class ProteusApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        NativeIroh.install(this)
    }
}
