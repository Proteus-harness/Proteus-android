package dev.proteus.remote

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonObject
import java.security.SecureRandom

/**
 * All state transitions run on the owning (main) dispatcher. Each connection owns its
 * watch, refresh timer and mutations. A reconnect creates fresh readers, never a replay queue.
 */
class ClientSession(
    private val scope: CoroutineScope,
    private val store: IdentityStore,
    private val connector: Connector,
    private val deviceName: String,
) {
    private val mutable = MutableStateFlow(ClientState())
    val state = mutable.asStateFlow()
    private var ui: ClientState
        get() = mutable.value
        set(value) { mutable.value = value }

    private val main = scope.coroutineContext.minusKey(Job)
    private val lifetime = Mutex()
    private var session: Job? = null
    private var connectedScope: CoroutineScope? = null
    private var remote: Remote? = null
    private var visible = false
    private var enabled = true
    private var invitation: PairTicket? = null
    private val drafts = mutableMapOf<String, String>()
    private val target = MutableStateFlow(Target(null))

    private data class Target(val chat: String?, val revision: Long = 0)

    fun start() {
        if (visible) return
        visible = true
        if (enabled && ui.phase != Phase.FORGETTING) begin()
    }

    fun stop() {
        visible = false
        if (ui.phase == Phase.FORGETTING) return
        session?.cancel()
        invitation = null
        ui = ui.withoutLiveData().copy(invitationPeer = null)
    }

    fun review(text: String) {
        if (ui.phase != Phase.UNPAIRED) return
        invitation = try { PairTicket.parse(text) } catch (_: Exception) { null }
        ui = ui.copy(
            invitationPeer = invitation?.desktop?.peer,
            notice = if (invitation == null) "Нужен действующий код подключения из Proteus Desktop." else null,
        )
    }

    fun dismissInvitation() {
        invitation = null
        ui = ui.copy(invitationPeer = null)
    }

    fun pair() {
        if (!visible || ui.phase != Phase.UNPAIRED || invitation == null) return
        ui = ClientState(Phase.PAIRING)
        enabled = true
        begin()
    }

    fun retry() {
        if (!visible || !ui.paired || ui.phase == Phase.FORGETTING) return
        enabled = true
        ui = ui.withoutLiveData().copy(phase = Phase.CONNECTING)
        begin()
    }

    fun disconnect() {
        if (ui.phase == Phase.FORGETTING) return
        session?.cancel()
        invitation = null
        enabled = false
        clearChats()
        ui = if (ui.paired) ClientState(Phase.OFFLINE, paired = true) else ClientState(Phase.UNPAIRED)
    }

    private fun clearChats() {
        drafts.clear()
        target.value = Target(null)
    }

    fun forget() {
        if (!ui.paired || ui.phase == Phase.FORGETTING) return
        enabled = false
        val oldSession = session
        val oldRemote = remote.takeIf { ui.online }
        ui = ClientState(Phase.FORGETTING)
        scope.launch {
            // Dropping the local identity is mandatory even if the server or Activity disappears.
            withContext(NonCancellable) {
                val erased = runCatching { store.erase() }.isSuccess
                val revoked = oldRemote != null && runCatching {
                    withTimeoutOrNull(3_000) { Reply.expect(oldRemote.call(Request.forget()), "ok") }
                }.getOrNull() != null
                oldSession?.cancelAndJoin()
                clearChats()
                ui = if (erased) {
                    ClientState(
                        Phase.UNPAIRED,
                        notice = if (revoked) null else "Ключ удалён с телефона. Удалите устройство и на компьютере.",
                    )
                } else {
                    ClientState(Phase.OFFLINE, paired = true, notice = "Не удалось удалить ключ. Повторите попытку.")
                }
            }
        }
    }

    private fun begin() {
        session?.cancel()
        session = scope.launch {
            // Wait for native shutdown before binding the same iroh identity again.
            lifetime.withLock {
                var backoff = 1_000L
                while (visible && enabled && isActive) {
                    try {
                        val client = establish() ?: return@withLock
                        try {
                            val chats = Reply.list(client.call(Request.list()))
                            val route = client.route()
                            currentCoroutineContext().ensureActive()
                            if (!enabled) return@withLock
                            ui = ui.copy(
                                phase = Phase.READY, chats = chats, fresh = ui.selected == null,
                                route = route, sending = null,
                            )
                            backoff = 1_000L
                            connected(client)
                        } finally {
                            connectedScope = null
                            remote = null
                            client.shutdown()
                        }
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: LinkageError) {
                        failed("Библиотека соединения недоступна. Проверьте сборку приложения.")
                        return@withLock
                    } catch (error: Exception) {
                        currentCoroutineContext().ensureActive()
                        if (!enabled) return@withLock
                        if (handleFailure(error)) return@withLock
                        ui = ui.withoutLiveData().copy(phase = Phase.RECONNECTING)
                        delay(backoff)
                        backoff = (backoff * 2).coerceAtMost(30_000L)
                    }
                }
            }
        }
    }

    private suspend fun establish(): Remote? {
        val ticket = invitation
        invitation = null
        val identity = if (ticket == null) {
            try {
                store.read()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                ui = ClientState(Phase.OFFLINE, paired = true, notice = "Не удалось открыть ключ. Удалите привязку и подключитесь заново.")
                enabled = false
                return null
            }
        } else {
            Identity(ticket.desktop, ByteArray(32).also(SecureRandom()::nextBytes))
        }
        if (identity == null) {
            ui = ClientState(Phase.UNPAIRED)
            enabled = false
            return null
        }
        if (ticket == null) {
            ui = ui.copy(
                paired = true,
                phase = if (ui.phase == Phase.RECONNECTING) Phase.RECONNECTING else Phase.CONNECTING,
            )
        }
        try {
            val client = connector.open(identity)
            try {
                if (ticket != null) {
                    Reply.expect(client.call(Request.pair(ticket.code, deviceName)), "paired")
                    try {
                        withContext(NonCancellable) { store.save(identity) }
                    } catch (_: Exception) {
                        withContext(NonCancellable) {
                            runCatching { withTimeoutOrNull(3_000) { client.call(Request.forget()) } }
                        }
                        failed("Не удалось сохранить ключ телефона. Попробуйте подключиться заново.")
                        client.shutdown()
                        return null
                    }
                    currentCoroutineContext().ensureActive()
                    ui = ui.copy(paired = true, phase = Phase.CONNECTING)
                }
                return client
            } catch (failure: Throwable) {
                client.shutdown()
                throw failure
            }
        } finally {
            identity.secret.fill(0)
        }
    }

    private fun failed(message: String) {
        if (ui.phase == Phase.FORGETTING) return
        enabled = false
        clearChats()
        ui = ClientState(if (ui.paired) Phase.OFFLINE else Phase.UNPAIRED, ui.paired, notice = message)
    }

    private fun handleFailure(error: Exception): Boolean {
        val description = when (error) {
            is ServerError -> if (error.code == "unavailable" && ui.paired) return false else error.description
            is ProtocolError -> "Не удалось прочитать ответ. Проверьте версии Proteus на обоих устройствах."
            else -> if (ui.paired) return false else "Подключение не удалось. Проверьте сеть и получите новый код на компьютере."
        }
        failed(description)
        return true
    }

    private suspend fun connected(client: Remote) = coroutineScope {
        connectedScope = this
        remote = client
        launch {
            while (isActive) {
                delay(2_000)
                val route = client.route()
                if (ui.online) ui = ui.copy(route = route)
            }
        }
        var first = true
        target.collectLatest { destination ->
            val initial = first
            first = false
            if (destination.chat == null) {
                if (initial) delay(12_000)
                while (currentCoroutineContext().isActive) {
                    val chats = Reply.list(client.call(Request.list()))
                    if (ui.online && target.value == destination) ui = ui.copy(chats = chats, fresh = true)
                    delay(12_000)
                }
            } else {
                try {
                    client.watch(destination.chat) { snapshot ->
                        withContext(main) {
                            if (ui.online && target.value == destination) receive(snapshot)
                        }
                    }
                    throw java.io.IOException()
                } catch (error: ServerError) {
                    if (error.code != "not_found") throw error
                    if (target.value == destination) {
                        select(null)
                        notice(error.description)
                    }
                }
            }
        }
    }

    private fun receive(snapshot: ChatState) {
        if (snapshot.chat != ui.selected) throw ProtocolError()
        val prompt = ui.prompt?.takeIf { it in snapshot.requests }
        ui = ui.copy(
            thread = snapshot, fresh = true, prompt = prompt,
            answers = if (prompt == null) emptyMap() else ui.answers,
            cancelledRun = ui.cancelledRun?.takeIf { it == snapshot.runId },
        )
    }

    fun notice(message: String?) { ui = ui.copy(notice = message) }

    fun select(chat: String?) {
        if (ui.phase == Phase.FORGETTING || ui.selected == chat) return
        ui = ui.copy(
            selected = chat, fresh = false, thread = null, prompt = null, answers = emptyMap(),
            cancelledRun = null, draft = drafts[chat].orEmpty(),
        )
        target.value = Target(chat, target.value.revision + 1)
    }

    fun refresh() {
        if (!ui.online) return
        ui = ui.copy(fresh = false)
        target.value = target.value.copy(revision = target.value.revision + 1)
    }

    fun edit(text: String) {
        val chat = ui.selected ?: return
        if (text.length > MAX_TEXT) {
            notice("Слишком длинное сообщение. Лимит — 32 000 байт.")
            return
        }
        if (text.isEmpty()) drafts.remove(chat) else drafts[chat] = text
        ui = ui.copy(draft = text)
    }

    fun prompt(request: Pending?) {
        if (request != null && (!ui.actionable || ui.thread?.requests?.contains(request) != true)) return
        ui = ui.copy(prompt = request, answers = emptyMap())
    }

    fun answer(id: String, answer: Answer) {
        if (ui.prompt is Pending.Input && answer.text.length <= MAX_TEXT) {
            ui = ui.copy(answers = ui.answers + (id to answer))
        }
    }

    fun create(project: String? = null) {
        if (!ui.actionable || ui.selected != null) return
        if (project != null && ui.chats.none { it.project == project }) return
        mutate(Action.CREATE, Request.create(project)) { select(Reply.created(it)) }
    }

    fun send() {
        val chat = ui.selected ?: return
        val draft = ui.draft
        if (!ui.canSend || draft.isBlank()) return
        val request = try { Request.send(chat, draft) } catch (error: ServerError) {
            notice(error.description)
            return
        }
        mutate(Action.SEND, request) {
            if (drafts[chat] == draft) {
                drafts.remove(chat)
                if (ui.selected == chat) ui = ui.copy(draft = "")
            }
        }
    }

    fun cancel() {
        val thread = ui.thread ?: return
        val run = thread.runId ?: return
        if (!ui.canCancel) return
        mutate(Action.CANCEL, Request.cancel(thread.chat, run)) {
            if (ui.thread?.chat == thread.chat && ui.thread?.runId == run) ui = ui.copy(cancelledRun = run)
        }
    }

    fun decide(approved: Boolean) {
        val pending = ui.prompt as? Pending.Approval ?: return
        respond(pending, Action.APPROVE, Request.approve(ui.selected ?: return, pending.id, approved))
    }

    fun submit() {
        val pending = ui.prompt as? Pending.Input ?: return
        val answers = pending.questions.associate { it.id to (ui.answers[it.id] ?: Answer()).values(it) }
        val request = try { Request.answer(ui.selected ?: return, pending, answers) } catch (error: ServerError) {
            notice(error.description)
            return
        }
        respond(pending, Action.ANSWER, request)
    }

    private fun respond(pending: Pending, action: Action, request: JsonObject) {
        val chat = ui.selected ?: return
        if (!ui.actionable || ui.thread?.requests?.contains(pending) != true) return
        mutate(action, request) {
            val thread = ui.thread
            if (thread != null && chat == thread.chat && pending in thread.requests) {
                receive(thread.copy(requests = thread.requests - pending))
            }
        }
    }

    private fun mutate(action: Action, request: JsonObject, success: (JsonObject) -> Unit) {
        val client = remote ?: return
        val live = connectedScope ?: return
        if (!ui.actionable || !live.isActive) return
        ui = ui.copy(sending = action, notice = null)
        live.launch {
            try {
                val reply = client.call(request)
                ensureActive()
                if (!ui.online) return@launch
                if (action != Action.CREATE) Reply.expect(reply, "ok")
                success(reply)
                ui = ui.copy(sending = null)
            } catch (error: ServerError) {
                if (error.code == "unauthorized" || error.code == "unavailable") throw error
                if (!ui.online) return@launch
                ui = ui.copy(sending = null, notice = error.description)
                if (error.code in setOf("stale", "busy", "not_found")) {
                    prompt(null)
                    refresh()
                }
            }
        }
    }
}
