package dev.proteus.remote

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonObject
import java.io.IOException

// Called only on Dispatchers.IO. Cancellation wakes Rust's select! even if this
// thread is blocked in JNI. The synchronous call returns before finally releases
// its handle, so the caller can immediately erase the seed or request buffer.
private suspend fun <T> nativeWait(cancel: () -> Unit, operation: () -> T): T =
    suspendCancellableCoroutine { continuation ->
        continuation.invokeOnCancellation { cancel() }
        if (continuation.isActive) continuation.resumeWith(runCatching(operation))
    }

object IrohConnector : Connector {
    override suspend fun open(identity: Identity): Remote = open(identity, 0)

    // The Android library rejects any non-zero port. Only the JVM fixture
    // supports the explicit loopback transport, without discovery or relays.
    internal suspend fun open(identity: Identity, loopbackPort: Int): Remote {
        val client = NativeIroh.create()
        try {
            return withContext(Dispatchers.IO) {
                withTimeoutOrNull(25_000) {
                    nativeWait({ NativeIroh.abort(client) }) {
                        NativeIroh.connect(
                            client, identity.secret, identity.desktop.peer,
                            identity.desktop.relay.orEmpty(), loopbackPort,
                        )
                    }
                    IrohRemote(client)
                } ?: throw IOException()
            }
        } catch (failure: Throwable) {
            release(client)
            throw failure
        }
    }
}

private suspend fun release(client: Long) {
    withContext(NonCancellable + Dispatchers.IO) { NativeIroh.shutdown(client) }
}

private class IrohRemote(private val client: Long) : Remote {
    private suspend fun <T> exchange(bytes: ByteArray, sendTimeout: Long, receive: suspend (Lines) -> T): T {
        val stream = NativeIroh.stream(client)
        val cancel = { NativeIroh.cancel(stream) }
        try {
            try {
                withTimeoutOrNull(sendTimeout) {
                    nativeWait(cancel) { NativeIroh.send(stream, bytes) }
                } ?: throw IOException()
            } finally {
                bytes.fill(0)
            }
            return receive(Lines { nativeWait(cancel) { NativeIroh.read(stream) } })
        } finally {
            // Releases this receive half with STOP_SENDING, including when the
            // watch was cancelled during onUpdate rather than a native read.
            NativeIroh.release(stream)
        }
    }

    override suspend fun call(request: JsonObject) = withContext(Dispatchers.IO) {
        withTimeoutOrNull(20_000) { exchange(Request.encode(request), 15_000) { it.single() } } ?: throw IOException()
    }

    override suspend fun callBinary(request: ByteArray) = withContext(Dispatchers.IO) {
        withTimeoutOrNull(150_000) { exchange(request, 120_000) { it.single() } } ?: throw IOException()
    }

    override suspend fun watch(chat: String, onUpdate: suspend (ChatState) -> Unit) {
        withContext(Dispatchers.IO) {
            exchange(Request.encode(Request.watch(chat)), 15_000) { it.watch(chat, onUpdate) }
        }
    }

    override suspend fun route() = withContext(Dispatchers.IO) {
        when (NativeIroh.route(client)) {
            1 -> Route.DIRECT
            2 -> Route.RELAY
            else -> Route.UNKNOWN
        }
    }

    override suspend fun shutdown() = release(client)
}
