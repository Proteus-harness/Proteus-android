package dev.proteus.remote

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.*
import org.junit.Test
import java.io.IOException

@OptIn(ExperimentalCoroutinesApi::class)
class ClientSessionTest {
    private class Memory : IdentityStore {
        var saved: Identity? = null
        var failWrite = false
        override suspend fun save(identity: Identity) {
            if (failWrite) throw IOException()
            saved = Identity(identity.desktop, identity.secret.copyOf())
        }
        override suspend fun read() = saved?.let { Identity(it.desktop, it.secret.copyOf()) }
        override suspend fun erase() {
            saved?.secret?.fill(0)
            saved = null
        }
    }

    private class DesktopDouble : Connector, Remote {
        var opened = 0
        var closed = 0
        var path = Route.RELAY
        var watching: String? = null
        var activeWatches = 0
        var calls = mutableListOf<String>()
        var fail: String? = null
        var failCode: String? = null
        var blocked: String? = null
        var latest = snapshot("a")
        var updates = Channel<ChatState>(Channel.UNLIMITED)
        var seenKey: ByteArray? = null

        override suspend fun open(identity: Identity): Remote {
            opened++
            seenKey?.let { assertTrue(it.contentEquals(identity.secret)) }
            seenKey = identity.secret.copyOf()
            return this
        }

        override suspend fun route() = path
        override suspend fun call(request: JsonObject): JsonObject {
            val op = request.getValue("op").jsonPrimitive.content
            calls.add(op)
            if (op == blocked) awaitCancellation()
            if (op == fail) throw failCode?.let { ServerError(it) } ?: IOException()
            return when (op) {
                "pair" -> Reply.read("""{"type":"paired","name":"P"}""")
                "new" -> Reply.read("""{"type":"created","chat":"b"}""")
                "list" -> Reply.read("""{"type":"chats","chats":[]}""")
                else -> Reply.read("""{"type":"ok"}""")
            }
        }

        override suspend fun watch(chat: String, onUpdate: suspend (ChatState) -> Unit) {
            check(++activeWatches == 1)
            watching = chat
            updates = Channel(Channel.UNLIMITED)
            try {
                onUpdate(latest.copy(chat = chat))
                for (update in updates) onUpdate(update)
            } finally {
                activeWatches--
                watching = null
                updates.close()
            }
        }

        override suspend fun shutdown() {
            check(activeWatches == 0)
            closed++
        }
    }

    private class Fixture(val store: Memory, val host: DesktopDouble, val app: ClientSession)

    private fun TestScope.fixture(paired: Boolean = true): Fixture {
        val store = Memory()
        val host = DesktopDouble()
        val app = ClientSession(backgroundScope, store, host, "Test")
        app.start()
        runCurrent()
        assertEquals(Phase.UNPAIRED, app.state.value.phase)
        app.review(invitation())
        assertNotNull(app.state.value.invitationPeer)
        assertEquals(0, host.opened)
        if (paired) {
            app.pair()
            runCurrent()
            assertEquals(Phase.READY, app.state.value.phase)
            assertNotNull(store.saved)
            assertEquals(listOf("pair", "list"), host.calls)
        }
        return Fixture(store, host, app)
    }

    @Test fun navigationBackgroundReconnectAndManualDisconnect() = runTest {
        val (store, host, app) = fixture().let { Triple(it.store, it.host, it.app) }
        app.select("a")
        runCurrent()
        app.edit("1")
        assertEquals("a", host.watching)
        app.select("b")
        runCurrent()
        assertEquals("b", host.watching)
        assertEquals("", app.state.value.draft)
        app.select("a")
        runCurrent()
        assertEquals("1", app.state.value.draft)
        assertEquals(Route.RELAY, app.state.value.route)
        host.path = Route.DIRECT
        advanceTimeBy(2_001)
        assertEquals(Route.DIRECT, app.state.value.route)
        app.stop()
        runCurrent()
        assertEquals(0, host.activeWatches)
        assertEquals(1, host.closed)
        assertFalse(app.state.value.actionable)
        app.start()
        runCurrent()
        assertEquals("a", host.watching)
        assertEquals(2, host.opened)
        assertEquals("1", app.state.value.draft)
        app.disconnect()
        app.stop()
        app.start()
        runCurrent()
        assertEquals(2, host.opened)
        assertEquals(Phase.OFFLINE, app.state.value.phase)
        assertNotNull(store.saved)
        app.retry()
        runCurrent()
        assertEquals(3, host.opened)
        app.select(null)
        app.forget()
        runCurrent()
        assertNull(store.saved)
        assertEquals(Phase.UNPAIRED, app.state.value.phase)
        assertEquals("forget", host.calls.last())
    }

    @Test fun mutationIsNeverReplayedAndTheDraftSurvives() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        f.host.fail = "send"
        f.app.edit("1")
        f.app.send()
        f.app.send()
        runCurrent()
        assertEquals(Phase.RECONNECTING, f.app.state.value.phase)
        assertEquals(ClientState.INTERRUPTED, f.app.state.value.notice)
        assertEquals("1", f.app.state.value.draft)
        f.host.fail = null
        advanceTimeBy(1_001)
        assertEquals("a", f.host.watching)
        assertEquals(1, f.host.calls.count { it == "send" })
        f.app.send()
        runCurrent()
        assertEquals(2, f.host.calls.count { it == "send" })
        assertEquals("", f.app.state.value.draft)
    }

    @Test fun createStreamCancelAndPendingRequestsUseOnlyCurrentState() = runTest {
        val f = fixture()
        f.app.create()
        runCurrent()
        assertEquals("b", f.host.watching)
        f.host.updates.send(snapshot("b").copy(runId = "r"))
        runCurrent()
        assertTrue(f.app.state.value.canCancel)
        f.app.cancel()
        runCurrent()
        assertFalse(f.app.state.value.canCancel)
        assertEquals("cancel", f.host.calls.last())
        val approval = Pending.Approval("p", "", "")
        f.host.updates.send(snapshot("b").copy(requests = listOf(approval)))
        runCurrent()
        f.app.prompt(approval)
        f.host.updates.send(snapshot("b"))
        runCurrent()
        f.app.decide(true)
        runCurrent()
        assertFalse("approve" in f.host.calls)
        f.host.updates.send(snapshot("b").copy(requests = listOf(approval)))
        runCurrent()
        f.app.prompt(approval)
        f.app.decide(false)
        runCurrent()
        assertEquals("approve", f.host.calls.last())
        assertNull(f.app.state.value.prompt)
        val question = Question("q", "", "", true, true, listOf(Choice("1", "")))
        val input = Pending.Input("p", "", listOf(question))
        f.host.updates.send(snapshot("b").copy(requests = listOf(input)))
        runCurrent()
        f.app.prompt(input)
        f.app.answer(question.id, Answer().select("1", true).selectFree(true).copy(text = "2"))
        f.app.submit()
        runCurrent()
        assertEquals("answer", f.host.calls.last())
        assertTrue(f.app.state.value.answers.isEmpty())
    }

    @Test fun forgettingAlwaysClearsLocalIdentityEvenIfHostHangs() = runTest {
        val f = fixture()
        f.host.blocked = "forget"
        f.app.forget()
        f.app.stop()
        runCurrent()
        assertNull(f.store.saved)
        advanceTimeBy(3_001)
        assertEquals(Phase.UNPAIRED, f.app.state.value.phase)
        assertEquals(1, f.host.closed)
        assertNotNull(f.app.state.value.notice)
    }

    @Test fun revokedAccessDoesNotReconnectOrKeepMessages() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        f.host.fail = "send"
        f.host.failCode = "unauthorized"
        f.app.edit("1")
        f.app.send()
        runCurrent()
        assertEquals(Phase.OFFLINE, f.app.state.value.phase)
        assertNull(f.app.state.value.thread)
        assertTrue(f.app.state.value.draft.isEmpty())
        advanceTimeBy(60_000)
        assertEquals(1, f.host.opened)
        f.app.forget()
        runCurrent()
        assertNull(f.store.saved)
    }

    @Test fun expiredPairIsNeitherPersistedNorAutomaticallyRetried() = runTest {
        val f = fixture(false)
        f.host.fail = "pair"
        f.host.failCode = "expired"
        f.app.pair()
        runCurrent()
        assertEquals(Phase.UNPAIRED, f.app.state.value.phase)
        assertNull(f.store.saved)
        advanceTimeBy(60_000)
        assertEquals(listOf("pair"), f.host.calls)
        assertEquals(1, f.host.closed)
    }

    @Test fun failedKeystoreWriteRevokesGrantAndCloses() = runTest {
        val f = fixture(false)
        f.store.failWrite = true
        f.app.pair()
        runCurrent()
        assertEquals(Phase.UNPAIRED, f.app.state.value.phase)
        assertNull(f.store.saved)
        assertEquals(listOf("pair", "forget"), f.host.calls)
        assertEquals(1, f.host.closed)
    }

    companion object {
        private fun snapshot(id: String) = ChatState(id, "", null, emptyList(), emptyList(), false)
    }
}
