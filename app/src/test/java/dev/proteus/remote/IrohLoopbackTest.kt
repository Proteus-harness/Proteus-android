package dev.proteus.remote

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.security.SecureRandom

// Only the host JVM library exports this private test peer.
private object Loopback {
    init { System.loadLibrary("proteus_phone") }
    external fun start(phoneSeed: ByteArray, protocol: String): String
    external fun finish()
}

class IrohLoopbackTest {
    @Test fun directQuicSupportsConcurrentMutationAndWatch() = runBlocking {
        withTimeout(15_000) {
            val seed = ByteArray(32).also(SecureRandom()::nextBytes)
            val host = withContext(Dispatchers.IO) { Loopback.start(seed, ALPN) }
            val identity = Identity(Desktop(host.substringBefore(':'), null), seed)
            val remote = try {
                IrohConnector.open(identity, host.substringAfter(':').toInt())
            } finally {
                seed.fill(0)
            }
            try {
                assertEquals(Route.DIRECT, remote.route())
                Reply.expect(remote.call(Request.list()), "chats")
                val updates = Channel<ChatState>(Channel.UNLIMITED)
                val watch = launch { remote.watch("t") { updates.send(it) } }
                assertEquals(null, updates.receive().runId)
                Reply.expect(remote.call(Request.cancel("t", "r")), "ok")
                assertEquals("r", updates.receive().runId)
                withTimeout(2_000) { watch.cancelAndJoin() }
                // The peer verifies the phone ID, ALPN, operations with FIN,
                // and receipt of STOP_SENDING(0) on the outstanding watch.
                withContext(Dispatchers.IO) { Loopback.finish() }
            } finally {
                remote.shutdown()
            }
        }
    }

    @Test fun cancellationInterruptsAConnectWithoutWaitingForTheDeadline() = runBlocking {
        // Hold the UDP port open but never answer an incoming QUIC handshake.
        DatagramSocket(0, InetAddress.getByName("127.0.0.1")).use { silent ->
            val seed = ByteArray(32).also(SecureRandom()::nextBytes)
            val desktop = Desktop("58" + "66".repeat(31), null)
            val connect = launch(Dispatchers.IO) {
                try {
                    IrohConnector.open(Identity(desktop, seed), silent.localPort).shutdown()
                } finally {
                    seed.fill(0)
                }
            }
            silent.soTimeout = 4_000
            withContext(Dispatchers.IO) { silent.receive(DatagramPacket(ByteArray(8), 8)) }
            assertTrue(connect.isActive)
            // Include the two-second bounded shutdown of the unresponsive
            // endpoint. A non-cancellable connect would block for 25 seconds.
            withTimeout(3_500) { connect.cancelAndJoin() }
        }
    }
}
