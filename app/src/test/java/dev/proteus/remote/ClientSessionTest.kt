package dev.proteus.remote

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.*
import org.junit.Test
import java.io.IOException
import java.util.UUID

@OptIn(ExperimentalCoroutinesApi::class)
class ClientSessionTest {
    private fun ClientSession.edit(text: String) = edit(state.value.draftVisit, text)
    private fun ClientSession.send(confirmed: Boolean = false) = send(state.value.draftVisit, confirmed)
    private fun ClientSession.beginPick(kind: PickKind) = beginPick(state.value.draftVisit, kind)
    private fun ClientSession.picked(kind: PickKind, files: List<PickedFile>) = picked(state.value.draftVisit, kind, files)
    private fun ClientSession.cancelImport() = cancelImport(state.value.draftVisit)

    @Test fun foregroundServiceKeepsTheSameWatchAndStopsWithItsLastOwner() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        val opened = f.host.opened
        val updates = f.host.updates
        f.app.keepConnected(true)
        f.app.stop()
        updates.send(snapshot("a").copy(runId = "background"))
        runCurrent()
        assertEquals("background", f.app.state.value.thread?.runId)
        f.app.start()
        runCurrent()
        assertEquals(opened, f.host.opened)
        assertSame(updates, f.host.updates)
        f.app.stop()
        f.app.keepConnected(false)
        runCurrent()
        assertNull(f.host.watching)
        assertFalse(f.app.state.value.fresh)
        f.app.start()
        runCurrent()
        assertEquals(opened + 1, f.host.opened)
        assertEquals(1, f.host.activeWatches)
    }

    @Test fun backgroundLeaseNeverOverridesExplicitDisconnect() = runTest {
        val f = fixture()
        f.app.keepConnected(true)
        f.app.stop()
        f.app.disconnect()
        runCurrent()
        f.app.start()
        runCurrent()
        assertEquals(Phase.OFFLINE, f.app.state.value.phase)
        assertEquals(0, f.host.activeWatches)
    }

    @Test fun loadingFirstPageDoesNotLoseAMessageThatSlidesOutOfTheTail() = runTest {
        val f = fixture()
        val cursor = HistoryCursor(UUID.randomUUID(), UUID.randomUUID(), 1)
        val tail = snapshot("a").copy(older = cursor, truncated = true,
            messages = listOf("a1", "a2").map { Message(it, "assistant", it, false) })
        f.host.latest = tail
        f.app.select("a")
        runCurrent()
        val gate = CompletableDeferred<Unit>()
        f.host.detailGate = gate
        f.app.loadOlder()
        runCurrent()
        f.host.updates.send(tail.copy(older = cursor.copy(before = 2), messages = tail.messages.drop(1)))
        runCurrent()
        gate.complete(Unit)
        runCurrent()
        assertEquals(listOf("prev", "a1"), f.app.state.value.history!!.messages.map { it.id })
        assertFalse(f.app.state.value.loadingHistory)
    }

    @Test fun pagesSurviveTailChangesButNeverLeakIntoANewVisit() = runTest {
        val f = fixture()
        val cursor = HistoryCursor(UUID.randomUUID(), UUID.randomUUID(), 1)
        val tail = snapshot("a").copy(older = cursor, truncated = true,
            messages = listOf("a1", "a2").map { Message(it, "assistant", it, false) })
        f.host.latest = tail
        f.app.select("a")
        runCurrent()
        f.app.loadOlder()
        f.app.loadOlder()
        runCurrent()
        val state = f.app.state
        assertEquals(1, f.host.calls.count { it == "history" })
        assertNull(state.value.older)
        assertEquals("Ранее", state.value.history!!.messages.single().text)
        f.host.updates.send(tail.copy(older = cursor.copy(before = 2), messages = tail.messages.drop(1)))
        runCurrent()
        assertEquals(listOf("prev", "a1"), state.value.history!!.messages.map { it.id })
        f.host.updates.send(tail)
        runCurrent()
        assertEquals(1, state.value.history!!.messages.size)
        f.app.refresh()
        runCurrent()
        assertNull(state.value.history)
        val gate = CompletableDeferred<Unit>()
        f.host.detailGate = gate
        f.app.loadOlder()
        runCurrent()
        f.app.select("b")
        gate.complete(Unit)
        runCurrent()
        assertNull(state.value.history)
        assertFalse(state.value.loadingHistory)
    }

    @Test fun lateDraftInputCannotChangeOrSendANewerVisit() = runTest {
        val f = fixture()
        val app = f.app
        app.select("a")
        runCurrent()
        app.edit("Draft A")
        val left = app.state.value.draftVisit

        app.select("b")
        runCurrent()
        app.edit("Draft B")
        app.edit(left, "late input A")
        assertEquals("Draft B", app.state.value.draft)
        app.send(left)
        runCurrent()
        assertFalse("send" in f.host.calls)

        app.select("a")
        runCurrent()
        assertEquals("Draft A", app.state.value.draft)
        val returned = app.state.value.draftVisit
        app.edit(returned, "New draft A")
        app.edit(left, "late again")
        assertEquals("New draft A", app.state.value.draft)
        app.refresh()
        runCurrent()
        app.stop()
        runCurrent()
        app.start()
        runCurrent()
        app.edit(returned, "Updated after reconnect")
        assertEquals("Updated after reconnect", app.state.value.draft)
        app.send(returned)
        runCurrent()
        assertEquals(1, f.host.calls.count { it == "send" })
    }

    @Test fun staleTextSendDoesNotSubmitTheSelectedChatsDraft() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        f.app.edit("Draft A")
        val previous = f.app.state.value.draftVisit
        f.app.select("b")
        runCurrent()
        f.app.edit("Draft B")
        f.app.send(previous, confirmed = true)
        runCurrent()
        assertEquals("Draft B", f.app.state.value.draft)
        assertFalse("send" in f.host.calls)
    }

    @Test fun latePickerResultCannotConsumeTheSameKindRequestedInTheNextChat() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        val old = f.app.state.value.draftVisit
        assertTrue(f.app.beginPick(old, PickKind.FILE))
        f.app.select("b")
        runCurrent()
        val current = f.app.state.value.draftVisit
        assertTrue(f.app.beginPick(current, PickKind.FILE))
        f.app.picked(old, PickKind.FILE, listOf(PickedFile { DraftFile("old.txt", false, byteArrayOf(1)) }))
        runCurrent()
        assertTrue(f.app.state.value.attachments.isEmpty())
        f.app.picked(current, PickKind.FILE, listOf(PickedFile { DraftFile("new.txt", false, byteArrayOf(2)) }))
        runCurrent()
        assertEquals("new.txt", f.app.state.value.attachments.single().name)
    }

    @Test fun aPastComposerCannotCancelTheNextChatsImport() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        val stale = f.app.state.value.draftVisit
        f.app.select("b")
        runCurrent()
        assertTrue(f.app.beginPick(PickKind.FILE))
        f.app.picked(PickKind.FILE, listOf(PickedFile { DraftFile("b.txt", false, byteArrayOf(1)) }))
        assertTrue(f.app.state.value.importing)
        f.app.cancelImport(stale)
        runCurrent()
        assertEquals("b.txt", f.app.state.value.attachments.single().name)
    }

    private class Memory : IdentityStore, LastChatStore {
        private var last: Pair<String, String?>? = null
        override fun lastChat(peer: String) = last?.takeIf { it.first == peer }?.second
        override fun rememberChat(peer: String, chat: String?) { last = peer to chat }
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
            last = null
        }
    }

    private class DesktopDouble : Connector, Remote {
        var opened = 0
        var closed = 0
        var path = Route.RELAY
        var catalog = emptyList<Pair<String, Long>>()
        var missing: String? = null
        var nextDirectory: CompletableDeferred<JsonObject>? = null
        var canBrowse = false
        var canCreateProject = false
        var projectRequest: JsonObject? = null
        var newProject: String? = null
        var watching: String? = null
        var activeWatches = 0
        var calls = mutableListOf<String>()
        var fail: String? = null
        var failCode: String? = null
        var blocked: String? = null
        var latest = snapshot("a")
        var snapshotGate: CompletableDeferred<Unit>? = null
        var updates = Channel<ChatState>(Channel.UNLIMITED)
        var seenKey: ByteArray? = null
        var binary: ByteArray? = null
        var binaryAck: CompletableDeferred<Unit>? = null
        var optionAck: CompletableDeferred<Unit>? = null
        var detailGate: CompletableDeferred<Unit>? = null
        var optionChanged: JsonObject? = null
        var selected = "opaque:base"

        override suspend fun open(identity: Identity): Remote {
            opened++
            seenKey?.let { assertTrue(it.contentEquals(identity.secret)) }
            seenKey = identity.secret.copyOf()
            return this
        }

        override suspend fun route() = path
        override suspend fun callBinary(request: ByteArray): JsonObject {
            binary = request
            val header = Json.parseToJsonElement(request.decodeToString(0, request.indexOf(10.toByte())))
            val reply = call(header.jsonObject)
            binaryAck?.await()
            return reply
        }

        override suspend fun call(request: JsonObject): JsonObject {
            val op = request.getValue("op").jsonPrimitive.content
            calls.add(op)
            if (op == blocked) awaitCancellation()
            if (op == fail) throw failCode?.let { ServerError(it) } ?: IOException()
            return when (op) {
                "pair" -> Reply.read("""{"type":"paired","name":"P"}""")
                "new" -> {
                    newProject = request["project"]?.jsonPrimitive?.content
                    Reply.read("""{"type":"created","chat":"b"}""")
                }
                "create_project" -> {
                    projectRequest = request
                    Reply.read("""{"type":"created","chat":"new-folder"}""")
                }
                "history" -> {
                    detailGate?.await()
                    Reply.read("""{"type":"history","chat":"a","cursor":${request["cursor"]},"page":{"clipped":false,
                        "messages":[{"id":"prev","role":"user","text":"Ранее","streaming":false}]}}""")
                }
                "tool_detail" -> {
                    detailGate?.await()
                    Reply.read(
                        """{"type":"tool_detail","chat":"a","watch":"00000000-0000-0000-0000-00000000000f",
                            "row":"row-5","detail":{"subject":"echo demo","output":"demo","truncated":false}}"""
                    )
                }
                "folders" -> Reply.read("""{"type":"folders","current":null,"folders":[{"id":"00000000-0000-0000-0000-00000000002a","name":"Demo"}],"truncated":false}""")
                "list" -> {
                    nextDirectory?.let {
                        nextDirectory = null
                        return it.await()
                    }
                    val rows = catalog.joinToString { (id, updated) ->
                        """{"id":"$id","title":"$id","workspace":"test","running":false,"pending":0,"updated_at_ms":$updated}"""
                    }
                    Reply.read("""{"type":"chats","chats":[$rows],"folders":$canBrowse,"create_project":$canCreateProject}""")
                }
                "options", "set_option" -> {
                    val chat = request.getValue("chat").jsonPrimitive.content
                    if (op == "set_option") {
                        optionChanged = request
                        optionAck?.await()
                        selected = request.getValue("value").jsonPrimitive.content
                    }
                    val value = if (chat == "a") selected else "opaque:base"
                    Reply.read("""{"type":"options","chat":"$chat","settings":[{"id":"model","name":"Модель","value":"$value","options":[{"name":"Базовая","value":"opaque:base"},{"name":"Другая","value":"opaque:next"}]}]}""")
                }
                else -> Reply.read("""{"type":"ok"}""")
            }
        }

        override suspend fun watch(chat: String, onUpdate: suspend (ChatState) -> Unit) {
            if (chat == missing) throw ServerError("not_found")
            check(++activeWatches == 1)
            watching = chat
            updates = Channel(Channel.UNLIMITED)
            try {
                snapshotGate?.await()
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
        val app = ClientSession(
            backgroundScope, store, host, "Test", StandardTestDispatcher(testScheduler), testScheduler.timeSource,
        )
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

    @Test fun aFolderThatHasNoChatCanBeOpenedWithoutSendingAPath() = runTest {
        val f = fixture(paired = false)
        f.host.canBrowse = true
        f.app.pair()
        runCurrent()
        val folder = f.app.folders(null).folders.single()
        assertEquals("Demo", folder.name)
        f.app.createProject(folder, "Новая папка")
        runCurrent()
        assertFalse("create_project" in f.host.calls)
        f.app.openFolder(folder)
        runCurrent()
        assertEquals(folder.id, f.host.newProject)
        assertEquals(folder.name, f.app.state.value.chats.single().workspace)
        assertEquals("b", f.host.watching)
        assertEquals(1, f.host.calls.count { it == "new" })
        assertFalse("send" in f.host.calls)
    }

    @Test fun creatingAChildOpensItsOwnIdleChatOnceWithoutStartingATask() = runTest {
        val f = fixture(paired = false)
        f.host.canBrowse = true
        f.host.canCreateProject = true
        f.app.pair()
        runCurrent()
        val parent = f.app.folders(null).folders.single()
        f.app.createProject(parent, "nested/child")
        runCurrent()
        assertFalse("create_project" in f.host.calls)
        f.app.createProject(parent, "  Проект 2.0  ")
        f.app.createProject(parent, "Проект 2.0")
        runCurrent()
        val request = f.host.projectRequest!!
        assertEquals(parent.id, request.getValue("parent").jsonPrimitive.content)
        assertEquals("Проект 2.0", request.getValue("name").jsonPrimitive.content)
        assertEquals("new-folder", f.host.watching)
        val summary = f.app.state.value.chats.single()
        assertEquals("Проект 2.0", summary.workspace)
        assertNotEquals(parent.id, summary.project)
        assertTrue(f.app.state.value.idle)
        assertEquals(1, f.host.calls.count { it == "create_project" })
        assertFalse(f.host.calls.any { it in setOf("new", "send", "send_files") })
    }

    @Test fun aPartiallyCreatedFolderIsNotRetriedOrOpenedAsItsParent() = runTest {
        val f = fixture(paired = false)
        f.host.canBrowse = true
        f.host.canCreateProject = true
        f.app.pair()
        runCurrent()
        val parent = f.app.folders(null).folders.single()
        f.host.fail = "create_project"
        f.host.failCode = "folder_created"
        f.app.createProject(parent, "Проект")
        runCurrent()
        assertEquals(ServerError("folder_created").description, f.app.state.value.notice)
        assertNull(f.app.state.value.selected)
        assertNull(f.host.watching)
        f.app.retry()
        runCurrent()
        assertEquals(1, f.host.calls.count { it == "create_project" })
        assertFalse("new" in f.host.calls)
    }

    @Test fun toolDetailsAreOnDemandAndDoNotSurviveLeavingAndReturningToTheSameChat() = runTest {
        val f = fixture()
        val watch = UUID(0L, 15L).toString()
        val row = Message("row-5", "tool", "exec", false, toolLayout = ToolLayout(watch = watch))
        f.host.latest = snapshot("a").copy(messages = listOf(row))
        f.app.select("a")
        runCurrent()
        assertFalse("tool_detail" in f.host.calls)
        val other = runCatching { f.app.toolDetail("b", watch, row.id) }.exceptionOrNull()
        assertEquals("stale", (other as ServerError).code)
        assertEquals(ToolDetail("echo demo", "demo", false), f.app.toolDetail("a", watch, row.id))
        f.host.detailGate = CompletableDeferred()
        val delayed = async { runCatching { f.app.toolDetail("a", watch, row.id) }.exceptionOrNull() }
        runCurrent()
        assertEquals(2, f.host.calls.count { it == "tool_detail" })
        f.app.select("b")
        runCurrent()
        f.app.select("a")
        val cached = runCatching { f.app.toolDetail("a", watch, row.id) }.exceptionOrNull()
        assertEquals("stale", (cached as ServerError).code)
        runCurrent()
        assertTrue(f.app.state.value.fresh)
        f.host.detailGate!!.complete(Unit)
        assertEquals("stale", (delayed.await() as ServerError).code)
        assertEquals(2, f.host.calls.count { it == "tool_detail" })
    }

    @Test fun initialSelectionUsesNewestThenColdStartRestoresOnlyTheChatId() = runTest {
        val f = fixture(paired = false)
        f.host.catalog = listOf("a" to 1L, "b" to 5L, "c" to 2L)
        f.app.pair()
        runCurrent()
        assertEquals("b", f.host.watching)
        f.app.select("a")
        f.app.edit("private draft")
        f.app.stop()
        runCurrent()

        val restarted = ClientSession(backgroundScope, f.store, f.host, "Test", StandardTestDispatcher(testScheduler))
        restarted.start()
        runCurrent()
        assertEquals("a", f.host.watching)
        assertEquals("", restarted.state.value.draft)
        assertTrue(restarted.state.value.fresh)
        assertFalse("send" in f.host.calls || "new" in f.host.calls)
        val peer = f.store.saved!!.desktop.peer
        assertEquals("a", f.store.lastChat(peer))
        restarted.forget()
        runCurrent()
        assertNull(f.store.lastChat(peer))
    }

    @Test fun missingChatFallsBackOnRetryAndWatchRaceWithoutReplayingCommands() = runTest {
        val f = fixture()
        f.app.select("old")
        runCurrent()
        f.app.disconnect()
        f.host.catalog = listOf("a" to 3L, "b" to 9L)
        f.app.retry()
        runCurrent()
        assertEquals("b", f.host.watching)
        f.app.stop()
        runCurrent()
        f.host.missing = "b"
        f.app.start()
        runCurrent()
        assertEquals("a", f.host.watching)
        assertEquals("a", f.store.lastChat(f.store.saved!!.desktop.peer))
        assertEquals(1, f.host.activeWatches)
        assertFalse("send" in f.host.calls || "new" in f.host.calls)
    }

    @Test fun invalidDirectoryCannotReplaceTheRememberedChatBeforeReady() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        f.app.disconnect()
        runCurrent()
        val peer = f.store.saved!!.desktop.peer
        assertEquals("a", f.store.lastChat(peer))
        f.host.nextDirectory = CompletableDeferred(Reply.read(
            """{"type":"chats","chats":[{"id":"b","title":"","workspace":"test","running":false,
                "pending":0,"updated_at_ms":10}],"folders":true,"create_project":"yes"}"""
        ))
        f.app.retry()
        runCurrent()
        assertEquals(Phase.OFFLINE, f.app.state.value.phase)
        assertEquals("a", f.store.lastChat(peer))
        assertEquals(0, f.host.activeWatches)
    }

    @Test fun malformedReconnectDoesNotDiscardDraftOrGrantActionsBeforeAValidRetry() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        f.app.edit("draft")
        f.app.stop()
        runCurrent()
        f.host.nextDirectory = CompletableDeferred(Reply.read("""{"type":"chats","chats":[],"folders":1}"""))
        f.app.start()
        runCurrent()
        assertEquals(Phase.OFFLINE, f.app.state.value.phase)
        assertFalse(f.app.state.value.actionable)
        assertEquals(0, f.host.activeWatches)
        advanceTimeBy(30_001)
        assertEquals(2, f.host.opened)
        f.app.retry()
        runCurrent()
        assertEquals("a", f.host.watching)
        assertEquals("draft", f.app.state.value.draft)
        assertFalse("send" in f.host.calls)
        f.app.stop()
        runCurrent()
        f.host.fail = "list"
        f.host.failCode = "unauthorized"
        f.app.start()
        runCurrent()
        assertEquals(Phase.OFFLINE, f.app.state.value.phase)
        assertNull(f.app.state.value.selected)
        assertEquals("", f.app.state.value.draft)
    }

    @Test fun intentionalDirectorySurvivesReconnectAndPeriodicRefresh() = runTest {
        val f = fixture()
        f.host.catalog = listOf("a" to 1L, "b" to 2L)
        f.app.select("a")
        runCurrent()
        f.app.select(null)
        f.app.stop()
        runCurrent()
        f.app.start()
        runCurrent()
        advanceTimeBy(12_100)
        assertNull(f.app.state.value.selected)
        assertNull(f.host.watching)
        assertEquals(2, f.app.state.value.chats.size)
        assertEquals("a", f.store.lastChat(f.store.saved!!.desktop.peer))
    }

    @Test fun drawerRefreshNeverRestartsAStreamAndStopsWhenHidden() = runTest {
        val (host, app) = fixture().let { it.host to it.app }
        app.select("a")
        runCurrent()
        app.edit("Сохраняется")
        app.showDirectory(true)
        runCurrent()
        assertEquals(2, host.calls.count { it == "list" })
        assertEquals("a", host.watching)
        assertEquals("Сохраняется", app.state.value.draft)
        advanceTimeBy(12_100)
        assertEquals(3, host.calls.count { it == "list" })
        app.showDirectory(false)
        advanceTimeBy(25_000)
        assertEquals(3, host.calls.count { it == "list" })
        assertEquals(1, host.calls.count { it == "options" })
        assertEquals(1, host.activeWatches)
        app.showDirectory(true)
        runCurrent()
        app.create()
        app.showDirectory(false)
        runCurrent()
        assertEquals("b", app.state.value.selected)
        app.select("a")
        runCurrent()
        assertEquals("Сохраняется", app.state.value.draft)
    }

    @Test fun reconnectWithVisibleSidebarConsumesTheHandshakeListOnlyOnce() = runTest {
        val f = fixture()
        f.app.select("a")
        f.app.showDirectory(true)
        runCurrent()
        f.app.edit("keep")
        f.app.stop()
        runCurrent()
        val before = f.host.calls.count { it == "list" }
        f.host.catalog = listOf("a" to 2L, "b" to 1L)
        f.app.start()
        runCurrent()
        assertEquals(listOf("a", "b"), f.app.state.value.chats.map { it.id })
        assertEquals("keep", f.app.state.value.draft)
        assertEquals(1, f.host.activeWatches)
        advanceTimeBy(11_999)
        assertEquals(before + 1, f.host.calls.count { it == "list" })
        advanceTimeBy(2)
        assertEquals(before + 2, f.host.calls.count { it == "list" })
    }

    @Test fun reopenBeforeDispatchRejectsThePreviousDrawerRead() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        val old = CompletableDeferred<JsonObject>()
        f.host.nextDirectory = old
        f.app.showDirectory(true)
        runCurrent()
        f.host.catalog = listOf("a" to 2L, "b" to 1L)
        f.app.showDirectory(false)
        f.app.showDirectory(true)
        old.complete(Reply.read("""{"type":"chats","chats":[]}"""))
        runCurrent()
        assertEquals(listOf("a", "b"), f.app.state.value.chats.map { it.id })
        assertEquals(1, f.host.activeWatches)
        assertEquals(3, f.host.calls.count { it == "list" })
    }

    @Test fun failedDrawerCatalogKeepsTheCurrentWatchAndDraft() = runTest {
        val (host, app) = fixture().let { it.host to it.app }
        app.select("a")
        runCurrent()
        app.edit("Текст")
        host.fail = "list"
        app.showDirectory(true)
        runCurrent()
        assertEquals(1, host.opened)
        assertEquals(1, host.activeWatches)
        assertTrue(app.state.value.actionable)
        assertEquals("Текст", app.state.value.draft)
        assertNotNull(app.state.value.notice)
        app.showDirectory(false)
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
        assertEquals(1, f.host.calls.count { it == "send" })
        f.app.send(confirmed = true)
        runCurrent()
        assertEquals(2, f.host.calls.count { it == "send" })
        assertEquals("", f.app.state.value.draft)
    }

    @Test fun returningShowsTheLastUpdateAndDraftButNeverReactivatesAnOldRequest() = runTest {
        val f = fixture()
        val approval = Pending.Approval("p", "Approval", "old detail")
        val message = Message("msg", "assistant", "in progress", true)
        f.app.select("a")
        runCurrent()
        f.app.edit("draft a")
        f.host.updates.send(snapshot("a").copy(
            messages = listOf(message), runId = "old", requests = listOf(approval),
        ))
        runCurrent()
        f.app.prompt(approval)
        assertEquals(approval, f.app.state.value.prompt)
        f.app.select("b")
        runCurrent()
        f.app.edit("draft b")
        f.host.snapshotGate = CompletableDeferred()
        f.app.select("a")
        val cached = f.app.state.value
        assertEquals("draft a", cached.draft)
        assertEquals("Базовая", cached.options.single().selectedName)
        val preview = cached.thread!!
        assertEquals(message.copy(streaming = false), preview.messages.single())
        assertTrue(preview.requests.isEmpty())
        assertNull(preview.runId)
        assertNull(cached.prompt)
        assertFalse(cached.fresh || cached.actionable || cached.canSend || cached.canCancel)
        runCurrent()
        assertEquals("a", f.host.watching)
        val previous = f.host.calls.toList()
        f.app.prompt(approval)
        f.app.decide(true)
        f.app.cancel()
        f.app.send()
        f.app.setOption("model", "opaque:next")
        f.app.ensureOptions()
        runCurrent()
        assertEquals(previous, f.host.calls)
        assertNull(f.app.state.value.prompt)
        f.host.latest = snapshot("a").copy(title = "fresh")
        f.host.snapshotGate!!.complete(Unit)
        runCurrent()
        assertEquals("fresh", f.app.state.value.thread!!.title)
        assertTrue(f.app.state.value.canSend)
        assertEquals(OptionsStatus.READY, f.app.state.value.optionsStatus)
        assertEquals(2, f.host.calls.count { it == "options" })
        assertEquals(1, f.host.activeWatches)
    }

    @Test fun modelPickerReusesTheLastReplyUntilExpiryOrExplicitRefresh() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        repeat(3) {
            f.app.ensureOptions()
            runCurrent()
        }
        assertEquals(1, f.host.calls.count { it == "options" })
        f.app.setOption("model", "opaque:next")
        runCurrent()
        f.app.ensureOptions()
        runCurrent()
        assertEquals("Другая", f.app.state.value.options.single().selectedName)
        assertEquals(1, f.host.calls.count { it == "options" })
        f.host.selected = "opaque:base"
        advanceTimeBy(60_001)
        f.app.ensureOptions()
        f.app.ensureOptions()
        runCurrent()
        assertEquals("Базовая", f.app.state.value.options.single().selectedName)
        assertEquals(2, f.host.calls.count { it == "options" })
        f.app.refresh()
        assertFalse(f.app.state.value.actionable)
        runCurrent()
        assertEquals(3, f.host.calls.count { it == "options" })
    }

    @Test fun reconnectExpiresHiddenChatSettingsAndChangingDesktopClearsAllPreviewsAndDrafts() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        f.app.edit("a private draft")
        f.app.select("b")
        runCurrent()
        f.app.stop()
        runCurrent()
        f.host.selected = "opaque:next"
        f.app.start()
        runCurrent()
        f.app.select("a")
        assertEquals("Базовая", f.app.state.value.options.single().selectedName)
        runCurrent()
        assertEquals("Другая", f.app.state.value.options.single().selectedName)
        f.app.stop()
        runCurrent()
        val old = f.store.saved!!
        val other = if (old.desktop.peer.startsWith("0")) "1" else "0"
        f.store.saved = Identity(Desktop(other.repeat(64), null), old.secret.copyOf())
        f.app.start()
        runCurrent()
        assertNull(f.app.state.value.selected)
        for (chat in listOf("a", "b")) {
            f.app.select(chat)
            assertNull(f.app.state.value.thread)
            assertTrue(f.app.state.value.options.isEmpty())
            assertEquals("", f.app.state.value.draft)
        }
    }

    @Test fun missingChatAndManualDisconnectDropCachedMessages() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        f.app.select("b")
        runCurrent()
        f.host.missing = "a"
        f.app.select("a")
        assertNotNull(f.app.state.value.thread)
        runCurrent()
        assertNull(f.app.state.value.selected)
        f.app.select("a")
        assertNull(f.app.state.value.thread)
        assertTrue(f.app.state.value.options.isEmpty())
        f.app.disconnect()
        f.app.retry()
        runCurrent()
        f.app.select("b")
        assertNull(f.app.state.value.thread)
        assertTrue(f.app.state.value.options.isEmpty())
    }

    @Test fun recentChatsEvictByRecencyAndSkipOversizedPreviews() {
        val recent = RecentChats(limit = 2, budget = 100)
        fun preview(id: String) = RecentChats.Preview(snapshot(id), emptyList(), null)
        recent.put(preview("a"))
        recent.put(preview("b"))
        recent.put(recent.take("a")!!)
        recent.put(preview("c"))
        recent.put(preview("x".repeat(60)))
        assertNull(recent.take("b"))
        assertNotNull(recent.take("a"))
        assertNotNull(recent.take("c"))
        assertNull(recent.take("x".repeat(60)))
        recent.put(preview("a".repeat(30)))
        recent.put(preview("b".repeat(30)))
        assertNull(recent.take("a".repeat(30)))
        assertNotNull(recent.take("b".repeat(30)))
    }

    @Test fun queueUsesOneSendAndNeverCancelsOrBypassesARequest() = runTest {
        val f = fixture()
        val active = snapshot("a").copy(runId = "one")
        f.host.latest = active
        f.app.select("a")
        runCurrent()
        val state = f.app.state
        assertTrue(state.value.canSend && state.value.canCancel && !state.value.idle)
        f.app.edit("Второе сообщение")
        f.app.send()
        f.app.send()
        assertFalse(state.value.canSend)
        runCurrent()
        assertEquals("", state.value.draft)
        assertTrue(state.value.canCancel)
        assertFalse("cancel" in f.host.calls)
        f.host.updates.send(active.copy(requests = listOf(Pending.Approval("p", "", ""))))
        runCurrent()
        f.app.edit("Ещё одно")
        f.app.send()
        assertFalse(state.value.canSend)
        f.app.cancel()
        runCurrent()
        f.host.updates.send(active)
        runCurrent()
        assertFalse(state.value.canSend)
        f.app.send()
        runCurrent()
        assertEquals(1, f.host.calls.count { it == "send" })
        assertEquals("Ещё одно", state.value.draft)
    }

    @Test fun chooseWhileRunningCanBeUndoneAndWaitsForIdleEvenAcrossQueueUpdates() = runTest {
        val f = fixture()
        f.host.latest = snapshot("a").copy(runId = "one")
        f.app.select("a")
        runCurrent()
        val visit = f.app.state.value.draftVisit
        fun pick(value: String) = f.app.chooseOption(visit, "model", "opaque:$value")
        pick("next")
        assertEquals(DeferredChoice("model", "opaque:next"), f.app.state.value.deferred)
        pick("base")
        assertNull(f.app.state.value.deferred)
        pick("next")
        f.host.updates.send(snapshot("a").copy(runId = "two"))
        f.host.updates.send(snapshot("a").copy(requests = listOf(Pending.OnDesktop("x", ""))))
        runCurrent()
        assertNull(f.host.optionChanged)
        repeat(2) { f.host.updates.send(snapshot("a")) }
        runCurrent()
        assertNull(f.app.state.value.deferred)
        assertEquals("opaque:next", f.app.state.value.options.single().value)
        assertEquals(1, f.host.calls.count { it == "set_option" })
        assertFalse("cancel" in f.host.calls)
    }

    @Test fun cachedModelCanBePickedWhileRefreshingAndIsAppliedOnlyAfterConfirmation() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        f.app.refreshOptions()
        assertEquals(OptionsStatus.LOADING, f.app.state.value.optionsStatus)
        f.app.chooseOption(f.app.state.value.draftVisit, "model", "opaque:next")
        assertNotNull(f.app.state.value.deferred)
        assertNull(f.host.optionChanged)
        runCurrent()
        assertEquals("opaque:next", f.app.state.value.options.single().value)
        assertEquals(1, f.host.calls.count { it == "set_option" })
    }

    @Test fun deferredChoicesDoNotFollowNavigationOrReconnectAndUnconfirmedQueueIsNotReplayed() = runTest {
        val f = fixture()
        f.host.latest = snapshot("a").copy(runId = "r")
        f.app.select("a")
        runCurrent()
        val old = f.app.state.value.draftVisit
        f.app.chooseOption(old, "model", "opaque:next")
        f.app.select("b")
        runCurrent()
        f.app.select("a")
        runCurrent()
        f.app.chooseOption(old, "model", "opaque:next")
        assertNull(f.app.state.value.deferred)
        f.app.chooseOption(f.app.state.value.draftVisit, "model", "opaque:next")
        assertNotNull(f.app.state.value.deferred)
        f.host.fail = "send"
        f.app.edit("Дополнение")
        f.app.send()
        runCurrent()
        assertNull(f.app.state.value.deferred)
        assertTrue(f.app.state.value.unconfirmed)
        f.host.fail = null
        f.host.latest = snapshot("a")
        advanceTimeBy(1_001)
        runCurrent()
        f.app.send()
        runCurrent()
        assertTrue(f.app.state.value.idle)
        assertEquals("Дополнение", f.app.state.value.draft)
        assertEquals(1, f.host.calls.count { it == "send" })
        assertNull(f.host.optionChanged)
    }

    @Test fun chatOptionsRefreshAfterWatchAndReconnectButNotOnEveryDelta() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        assertEquals(OptionsStatus.READY, f.app.state.value.optionsStatus)
        assertEquals("Базовая", f.app.state.value.options.single().selectedName)
        f.host.updates.send(snapshot("a").copy(runId = "r"))
        runCurrent()
        f.app.setOption("model", "opaque:next")
        f.host.updates.send(snapshot("a"))
        runCurrent()
        f.app.setOption("model", "unknown")
        f.app.setOption("other", "opaque:next")
        f.app.setOption("model", "opaque:base")
        runCurrent()
        assertNull(f.host.optionChanged)
        assertEquals(1, f.host.calls.count { it == "options" })
        f.app.refreshOptions()
        f.app.setOption("model", "opaque:next")
        runCurrent()
        assertNull(f.host.optionChanged)
        f.app.setOption("model", "opaque:next")
        f.app.setOption("model", "opaque:next")
        runCurrent()
        assertEquals(1, f.host.calls.count { it == "set_option" })
        assertEquals("a", f.host.optionChanged!!.getValue("chat").jsonPrimitive.content)
        assertEquals("model", f.host.optionChanged!!.getValue("setting").jsonPrimitive.content)
        assertEquals("Другая", f.app.state.value.options.single().selectedName)
        f.app.stop()
        runCurrent()
        f.host.selected = "opaque:base"
        f.app.start()
        runCurrent()
        assertEquals(3, f.host.calls.count { it == "options" })
        assertEquals("Базовая", f.app.state.value.options.single().selectedName)
    }

    @Test fun delayedOptionResponseCannotChangeTheNextChat() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        f.host.optionAck = CompletableDeferred()
        f.app.setOption("model", "opaque:next")
        runCurrent()
        assertEquals(Action.SET_OPTION, f.app.state.value.sending)
        f.app.select("b")
        runCurrent()
        assertTrue(f.app.state.value.options.isEmpty())
        f.host.optionAck!!.complete(Unit)
        runCurrent()
        assertEquals("b", f.host.watching)
        assertEquals("Базовая", f.app.state.value.options.single().selectedName)
        assertEquals(OptionsStatus.READY, f.app.state.value.optionsStatus)
        f.app.select("a")
        assertEquals("Другая", f.app.state.value.options.single().selectedName)
        runCurrent()
        assertEquals("Другая", f.app.state.value.options.single().selectedName)
        assertEquals(2, f.host.calls.count { it == "options" })
    }

    @Test fun refusedOptionMustNotRestartTheNextChatOrLeaveItsOptionsDeferred() = runTest {
        for (warm in listOf(false, true)) for (code in listOf("stale", "busy", "not_found", "invalid")) {
            val f = fixture()
            if (warm) {
                f.app.select("b")
                runCurrent()
            }
            f.app.select("a")
            runCurrent()
            f.host.optionAck = CompletableDeferred()
            f.app.setOption("model", "opaque:next")
            runCurrent()
            f.app.select("b")
            runCurrent()
            val stream = f.host.updates
            f.host.optionAck!!.completeExceptionally(ServerError(code))
            runCurrent()
            assertSame(stream, f.host.updates)
            assertEquals(ServerError(code).description, f.app.state.value.notice)
            assertEquals(OptionsStatus.READY, f.app.state.value.optionsStatus)
            assertEquals("opaque:base", f.app.state.value.options.single().value)
            assertEquals(2, f.host.calls.count { it == "options" })
            assertEquals(1, f.host.calls.count { it == "set_option" })
            f.app.disconnect()
            runCurrent()
        }
    }

    @Test fun lateUploadRefusalRestoresItsDraftWithoutResettingAnotherChat() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        f.app.edit("first")
        assertTrue(f.app.beginPick(PickKind.FILE))
        f.app.picked(PickKind.FILE, listOf(PickedFile { DraftFile("x", false, byteArrayOf(7)) }))
        runCurrent()
        f.host.binaryAck = CompletableDeferred()
        f.app.send()
        runCurrent()
        f.app.select("b")
        f.app.edit("second")
        runCurrent()
        val stream = f.host.updates
        f.host.binaryAck!!.completeExceptionally(ServerError("busy"))
        runCurrent()
        assertSame(stream, f.host.updates)
        assertEquals("second", f.app.state.value.draft)
        f.app.select("a")
        runCurrent()
        assertEquals("first", f.app.state.value.draft)
        assertEquals("x", f.app.state.value.attachments.single().name)
        assertFalse(f.app.state.value.unconfirmed)
        assertEquals(1, f.host.calls.count { it == "send_files" })
    }

    @Test fun optionalSettingsDoNotBreakOlderPeersOrOrdinarySends() = runTest {
        val f = fixture()
        f.host.fail = "options"
        f.host.failCode = "unsupported"
        f.app.select("a")
        runCurrent()
        assertEquals(OptionsStatus.UNSUPPORTED, f.app.state.value.optionsStatus)
        f.app.edit("1")
        f.app.send()
        runCurrent()
        assertEquals("send", f.host.calls.last())
        assertNull(f.host.binary)
        f.host.failCode = null
        f.app.refreshOptions()
        runCurrent()
        assertEquals(OptionsStatus.ERROR, f.app.state.value.optionsStatus)
        assertEquals(Phase.READY, f.app.state.value.phase)
        f.host.fail = null
        f.app.refreshOptions()
        runCurrent()
        assertEquals(OptionsStatus.READY, f.app.state.value.optionsStatus)
    }

    @Test fun pickerSurvivesBackgroundButNeverAttachesToAnotherChat() = runTest {
        val f = fixture()
        val source = PickedFile { DraftFile("x", false, byteArrayOf(1)) }
        f.app.select("a")
        runCurrent()
        assertTrue(f.app.beginPick(PickKind.FILE))
        f.app.stop()
        runCurrent()
        f.app.picked(PickKind.FILE, listOf(source, source))
        f.app.start()
        runCurrent()
        val ids = f.app.state.value.attachments.map { it.id }
        assertEquals(2, ids.distinct().size)
        assertNull(f.app.photoBytes(ids.first()))
        f.app.removeFile(ids.first())
        assertTrue(f.app.beginPick(PickKind.FILE))
        f.app.select("b")
        f.app.picked(PickKind.FILE, listOf(PickedFile { error("stale picker result") }))
        runCurrent()
        assertTrue(f.app.state.value.attachments.isEmpty())
        assertNull(f.app.state.value.notice)
        f.app.select("a")
        runCurrent()
        assertEquals(ids.last(), f.app.state.value.attachments.single().id)
        assertTrue(f.app.beginPick(PickKind.FILE))
        f.app.picked(PickKind.FILE, List(4) { source })
        runCurrent()
        assertEquals(TOO_MANY, f.app.state.value.notice)
        assertEquals(1, f.app.state.value.attachments.size)
        f.app.disconnect()
        f.app.retry()
        runCurrent()
        f.app.select("a")
        runCurrent()
        assertTrue(f.app.state.value.attachments.isEmpty())
    }

    @Test fun cancelledImportAndPartialReadDoNotEraseTextOrOldAttachments() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        f.app.edit("1")
        val photo = PickedFile { DraftFile("x", true, "GIF89a".encodeToByteArray()) }
        assertTrue(f.app.beginPick(PickKind.PHOTO))
        f.app.picked(PickKind.PHOTO, listOf(photo, PickedFile { throw IOException() }))
        assertTrue(f.app.state.value.importing)
        assertFalse(f.app.state.value.canSend)
        runCurrent()
        val meta = f.app.state.value.attachments.single()
        assertTrue(f.app.state.value.notice!!.contains(CANNOT_READ))
        assertArrayEquals("GIF89a".encodeToByteArray(), f.app.photoBytes(meta.id))
        assertTrue(f.app.beginPick(PickKind.PHOTO))
        f.app.picked(PickKind.PHOTO, listOf(photo))
        f.app.cancelImport()
        runCurrent()
        assertEquals(listOf(meta), f.app.state.value.attachments)
        assertEquals("1", f.app.state.value.draft)
        assertTrue(f.app.state.value.canSend)
    }

    @Test fun photoEditorReplacesOneCopyAndRejectsStaleResultsAfterSwitchingChats() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        val source = "GIF89a".encodeToByteArray()
        val jpeg = byteArrayOf(-1, -40, -1, 0)
        f.app.edit("1")
        assertTrue(f.app.beginPick(PickKind.PHOTO))
        f.app.picked(PickKind.PHOTO, List(2) { PickedFile { DraftFile("x.gif", true, source) } })
        runCurrent()
        val original = f.app.state.value.attachments
        f.app.previewPhoto(original.first().id)
        val stale = f.app.photoEditor.value!!
        f.app.send()
        runCurrent()
        assertFalse("send_files" in f.host.calls)
        f.app.select("b")
        runCurrent()
        assertNull(f.app.photoEditor.value)
        assertNotNull(f.app.applyPhoto(stale, jpeg))
        assertTrue(f.app.state.value.attachments.isEmpty())
        f.app.select("a")
        runCurrent()
        assertEquals(original, f.app.state.value.attachments)
        f.app.previewPhoto(original.first().id)
        val edit = f.app.photoEditor.value!!
        assertNotNull(f.app.applyPhoto(stale, jpeg))
        f.app.closePhoto(stale)
        assertSame(edit, f.app.photoEditor.value)
        assertNotNull(f.app.applyPhoto(edit, source))
        assertEquals(LARGE_PHOTO, f.app.applyPhoto(edit, ByteArray(MAX_FILE_BYTES)))
        assertEquals(original, f.app.state.value.attachments)
        f.app.stop()
        f.app.start()
        runCurrent()
        assertSame(edit, f.app.photoEditor.value)
        assertNull(f.app.applyPhoto(edit, jpeg))
        assertNull(f.app.photoEditor.value)
        val changed = f.app.state.value.attachments
        assertEquals(2, changed.size)
        assertEquals(original.last(), changed.last())
        assertNotEquals(original.first().id, changed.first().id)
        assertEquals("x-пометки.jpg", changed.first().name)
        assertArrayEquals(jpeg, f.app.photoBytes(changed.first().id))
        assertArrayEquals("GIF89a".encodeToByteArray(), f.app.photoBytes(changed.last().id))
        assertArrayEquals("GIF89a".encodeToByteArray(), source)
        assertEquals("1", f.app.state.value.draft)
        f.app.previewPhoto(changed.last().id)
        f.app.disconnect()
        assertNull(f.app.photoEditor.value)
        assertNull(f.app.photoBytes(changed.last().id))
    }

    @Test fun binaryAckClearsOnlyTheSubmittedDraftAndNeverLaterEdits() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        f.app.edit("1")
        assertTrue(f.app.beginPick(PickKind.FILE))
        f.app.picked(PickKind.FILE, listOf(PickedFile { DraftFile("x", false, byteArrayOf(7)) }))
        runCurrent()
        f.host.binaryAck = CompletableDeferred()
        f.app.send()
        runCurrent()
        assertEquals(Action.SEND, f.app.state.value.sending)
        assertFalse(f.app.beginPick(PickKind.FILE))
        assertEquals(7.toByte(), f.host.binary!!.last())
        f.app.edit("2")
        f.app.select("b")
        f.app.edit("3")
        runCurrent()
        f.host.binaryAck!!.complete(Unit)
        runCurrent()
        assertTrue(f.host.binary!!.all { it == 0.toByte() })
        assertEquals("3", f.app.state.value.draft)
        f.app.select("a")
        runCurrent()
        assertEquals("2", f.app.state.value.draft)
        assertTrue(f.app.state.value.attachments.isEmpty())
        assertFalse(f.app.state.value.unconfirmed)
    }

    @Test fun lostBinaryAckRequiresExplicitRetryAndRejectionPreservesDraft() = runTest {
        val f = fixture()
        f.app.select("a")
        runCurrent()
        assertTrue(f.app.beginPick(PickKind.FILE))
        f.app.picked(PickKind.FILE, listOf(PickedFile { DraftFile("x", false, byteArrayOf(7)) }))
        runCurrent()
        val file = f.app.state.value.attachments.single()
        f.host.fail = "send_files"
        f.app.send()
        runCurrent()
        assertEquals(Phase.RECONNECTING, f.app.state.value.phase)
        assertTrue(f.app.state.value.unconfirmed)
        assertTrue(f.host.binary!!.all { it == 0.toByte() })
        advanceTimeBy(1_001)
        f.app.send()
        runCurrent()
        assertEquals(1, f.host.calls.count { it == "send_files" })
        assertEquals(file, f.app.state.value.attachments.single())
        f.host.failCode = "too_large"
        f.app.send(confirmed = true)
        runCurrent()
        assertFalse(f.app.state.value.unconfirmed)
        assertEquals(file, f.app.state.value.attachments.single())
        assertTrue(f.app.state.value.canSend)
        f.host.fail = null
        f.app.send()
        runCurrent()
        assertTrue(f.app.state.value.attachments.isEmpty())
        assertEquals(3, f.host.calls.count { it == "send_files" })
        assertFalse("send" in f.host.calls)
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
