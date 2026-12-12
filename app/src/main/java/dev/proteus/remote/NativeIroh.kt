package dev.proteus.remote

import android.app.Application
import androidx.annotation.Keep

/** Process-local native handles. The JNI boundary never retains a JVM byte array. */
@Keep
internal object NativeIroh {
    init { System.loadLibrary("proteus_phone") }

    external fun install(application: Application)
    external fun create(): Long
    external fun connect(client: Long, seed: ByteArray, peer: String, relay: String, loopbackPort: Int)
    external fun abort(client: Long)
    external fun shutdown(client: Long)
    external fun route(client: Long): Int

    external fun stream(client: Long): Long
    external fun send(stream: Long, request: ByteArray)
    external fun read(stream: Long): ByteArray
    external fun cancel(stream: Long)
    external fun release(stream: Long)
}
