package dev.proteus.remote

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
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
import kotlinx.coroutines.runInterruptible
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonObject
import java.security.SecureRandom
import kotlin.time.Duration.Companion.minutes
import kotlin.time.TimeMark
import kotlin.time.TimeSource

// Optional navigation preference, independent of the transport identity and transcript.
interface LastChatStore {
    fun lastChat(peer: String): String?
    fun rememberChat(peer: String, chat: String?)
}

/**
 * All state transitions run on the owning (main) dispatcher. Each connection owns its
 * watch, refresh timer and mutations. A reconnect creates fresh readers, never a replay queue.
 */
class ClientSession(
    private val scope: CoroutineScope,
    private val store: IdentityStore,
    private val connector: Connector,
    private val deviceName: String,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val clock: TimeSource = TimeSource.Monotonic,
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
    private val drafts = mutableMapOf<String, MessageDraft>()
    private val imports = mutableMapOf<String, Job>()
    private val editing = MutableStateFlow<DraftPhotoEditor?>(null)
    internal val photoEditor = editing.asStateFlow()
    private val readLock = Mutex()
    private var picker: Pair<String, PickKind>? = null
    private var optionsJob: Job? = null
    private val recent = RecentChats()
    private var optionsCheckedAt: TimeMark? = null
    private val target = MutableStateFlow(Target(null))
    private val directoryOpen = MutableStateFlow(false)
    private val navigation = store as? LastChatStore
    private var peer: String? = null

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
        picker = null
        editing.value = null
        optionsJob?.cancel()
        recent.clear()
        optionsCheckedAt = null
        imports.values.toList().forEach { it.cancel() }
        imports.clear()
        drafts.clear()
        directoryOpen.value = false
        peer = null
        target.value = Target(null)
    }

    fun forget() {
        if (!ui.paired || ui.phase == Phase.FORGETTING) return
        enabled = false
        val oldSession = session
        val oldRemote = remote.takeIf { ui.online }
        peer = null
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
                            val directory = client.call(Request.list())
                            val chats = Reply.list(directory)
                            val route = client.route()
                            currentCoroutineContext().ensureActive()
                            if (!enabled) return@withLock
                            // Revision zero means no explicit navigation in this workspace.
                            // Back to the directory must survive a reconnect, as must an
                            // active watch even when a newly created chat isn't listed yet.
                            if (target.value.revision == 0L) {
                                val saved = peer?.let { navigation?.lastChat(it) }
                                val chat = chats.firstOrNull { it.id == saved } ?: chats.maxByOrNull { it.updated }
                                if (chat != null) select(chat.id)
                            }
                            ui = ui.copy(
                                phase = Phase.READY, chats = chats, fresh = ui.selected == null,
                                route = route, sending = null, supportsFolders = Reply.supportsFolders(directory),
                                supportsCreateProject = Reply.supportsCreateProject(directory),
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
                clearChats()
                ui = ClientState(Phase.OFFLINE, paired = true, notice = "Не удалось открыть ключ. Удалите привязку и подключитесь заново.")
                enabled = false
                return null
            }
        } else {
            Identity(ticket.desktop, ByteArray(32).also(SecureRandom()::nextBytes))
        }
        if (identity == null) {
            clearChats()
            ui = ClientState(Phase.UNPAIRED)
            enabled = false
            return null
        }
        if (peer != null && peer != identity.desktop.peer) {
            clearChats()
            ui = ClientState()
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
                peer = identity.desktop.peer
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
        // Even a short reconnect can install a new provider list on Desktop.
        optionsCheckedAt = null
        recent.expireOptions()
        // The drawer is a second reader. Opening it must not interrupt the
        // selected chat's stream or mark a stale transcript as actionable.
        launch {
            directoryOpen.collectLatest { open ->
                if (!open) return@collectLatest
                while (currentCoroutineContext().isActive && ui.selected != null) {
                    val destination = target.value
                    try {
                        val chats = Reply.list(client.call(Request.list()))
                        currentCoroutineContext().ensureActive()
                        if (ui.online && directoryOpen.value && target.value == destination) {
                            ui = ui.copy(chats = chats)
                        }
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (error: Exception) {
                        currentCoroutineContext().ensureActive()
                        if (error is ServerError && error.code == "unauthorized") throw error
                        if (directoryOpen.value && target.value == destination) {
                            notice("Не удалось обновить список чатов.")
                        }
                    }
                    delay(12_000)
                }
            }
        }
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
                    var firstState = true
                    client.watch(destination.chat) { snapshot ->
                        withContext(main) {
                            if (ui.online && target.value == destination) {
                                receive(snapshot)
                                if (firstState) {
                                    firstState = false
                                    ensureOptions()
                                }
                            }
                        }
                    }
                    throw java.io.IOException()
                } catch (error: ServerError) {
                    if (error.code != "not_found") throw error
                    if (ui.online && target.value == destination) {
                        val remaining = ui.chats.filterNot { it.id == destination.chat }
                        // Discard the inaccessible preview before switching away.
                        ui = ui.copy(chats = remaining, thread = null)
                        val next = remaining.maxByOrNull { it.updated }?.id
                        if (next == null) peer?.let { navigation?.rememberChat(it, null) }
                        select(next)
                        if (next == null) notice(error.description)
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

    internal fun showDirectory(open: Boolean) {
        directoryOpen.value = open && ui.selected != null
    }

    fun select(chat: String?) {
        if (ui.phase == Phase.FORGETTING || ui.selected == chat) return
        optionsJob?.cancel()
        picker = null
        editing.value = null
        val preview = chat?.let(recent::take)
        ui.thread?.let { recent.put(RecentChats.Preview(it.preview(), ui.options, optionsCheckedAt)) }
        optionsCheckedAt = preview?.checkedAt
        ui = (drafts[chat] ?: MessageDraft()).apply(ui.copy(
            selected = chat, fresh = false, thread = preview?.thread, prompt = null, answers = emptyMap(),
            cancelledRun = null, options = preview?.options.orEmpty(), optionsStatus = OptionsStatus.IDLE,
        ), chat in imports)
        target.value = Target(chat, target.value.revision + 1)
        if (chat != null) peer?.let { navigation?.rememberChat(it, chat) }
    }

    fun refresh() {
        if (!ui.online) return
        optionsJob?.cancel()
        optionsCheckedAt = null
        ui = ui.awaitingSnapshot()
        target.value = target.value.copy(revision = target.value.revision + 1)
    }

    fun edit(text: String) {
        val chat = ui.selected ?: return
        if (text.length > MAX_TEXT) {
            notice("Слишком длинное сообщение. Лимит — 32 000 байт.")
            return
        }
        val draft = drafts.getOrPut(chat, ::MessageDraft)
        draft.text = text
        draft.revision++
        showDraft(chat, draft)
    }

    private fun showDraft(chat: String, draft: MessageDraft) {
        draft.clearIfEmpty()
        if (ui.selected == chat) ui = draft.apply(ui, chat in imports)
        if (draft.text.isEmpty() && draft.files.isEmpty() && chat !in imports) drafts.remove(chat, draft)
    }

    internal fun photoBytes(id: String): ByteArray? =
        drafts[ui.selected]?.files?.firstOrNull { it.meta.id == id && it.meta.image }?.bytes

    private fun freeDraftBytes(): Int {
        val maximum = (Runtime.getRuntime().maxMemory() / 4)
            .coerceIn(4L * MAX_FILE_BYTES, 12L * MAX_FILE_BYTES)
        val used = drafts.values.sumOf { entry -> entry.files.sumOf { it.meta.size } }
        return (maximum - used).toInt().coerceAtLeast(0)
    }

    internal fun previewPhoto(id: String) {
        if (!ui.canPick || editing.value != null || picker != null) return
        val image = ui.attachments.firstOrNull { it.image && it.id == id } ?: return
        editing.value = DraftPhotoEditor(image)
    }

    internal fun closePhoto(editor: DraftPhotoEditor) {
        editing.compareAndSet(editor, null)
    }

    internal fun remainingPhotoBytes(editor: DraftPhotoEditor): Int {
        if (editing.value !== editor || !ui.canPick) return 0
        // A pending import in a different chat may already be using the free
        // space. A replacement no larger than the original always fits.
        return photoBudget(editor.image, ui.attachments, if (readLock.isLocked) 0 else freeDraftBytes())
    }

    // The JPEG was prepared off the main thread. Check the session, occurrence
    // and available space again before replacing just this draft's entry.
    internal fun applyPhoto(editor: DraftPhotoEditor, jpeg: ByteArray): String? {
        val changed = "Черновик изменился. Откройте фото ещё раз."
        val chat = ui.selected ?: return changed
        val draft = drafts[chat] ?: return changed
        val index = draft.files.indexOfFirst { it.meta == editor.image }
        if (index < 0 || editing.value !== editor || !ui.canPick) return changed
        if (jpeg.size > remainingPhotoBytes(editor)) return LARGE_PHOTO
        if (imageFormat(jpeg) != "jpg") return "Не удалось подготовить JPEG-копию."
        val replacement = DraftFile(markedName(editor.image.name), true, jpeg)
        draft.files = draft.files.toMutableList().also { it[index] = replacement }
        editing.value = null
        showDraft(chat, draft)
        return null
    }

    internal fun removeFile(id: String) {
        val chat = ui.selected ?: return
        val draft = drafts[chat] ?: return
        if (!ui.canPick || editing.value != null) return
        draft.files = draft.files.filterNot { it.meta.id == id }
        showDraft(chat, draft)
    }

    internal fun cancelImport() {
        val chat = ui.selected ?: return
        imports.remove(chat)?.cancel()
        drafts[chat]?.let { showDraft(chat, it) }
    }

    // The system picker may background the Activity. Its result belongs only
    // to the chat that launched it, even after rotation or a reconnect.
    internal fun beginPick(kind: PickKind): Boolean {
        val chat = ui.selected ?: return false
        if (!ui.canPick || picker != null || editing.value != null) return false
        if (ui.attachments.size >= MAX_FILES) {
            notice(TOO_MANY)
            return false
        }
        picker = chat to kind
        return true
    }

    internal fun picked(kind: PickKind, sources: List<PickedFile>) {
        val (chat, requested) = picker ?: return
        if (kind != requested) return
        picker = null
        if (sources.isEmpty() || chat != ui.selected || !ui.canPick) return
        if (sources.size + ui.attachments.size > MAX_FILES) {
            notice(TOO_MANY)
            return
        }
        val draft = drafts.getOrPut(chat, ::MessageDraft)
        val job = scope.launch(start = CoroutineStart.LAZY) {
            try {
                // Only one batch allocates at a time. Existing drafts in
                // other chats are never silently evicted to make room.
                readLock.withLock {
                    val available = freeDraftBytes()
                    val files = draft.files
                    val batch = runInterruptible(io) {
                        readPicked(sources, kind, files, available)
                    }
                    ensureActive()
                    if (drafts[chat] !== draft) return@withLock
                    draft.files = files + batch.files
                    if (ui.selected == chat && batch.warning != null) notice(batch.warning)
                }
            } finally {
                if (imports[chat] == coroutineContext[Job]) {
                    imports.remove(chat)
                    if (drafts[chat] === draft) showDraft(chat, draft)
                }
            }
        }
        imports[chat] = job
        showDraft(chat, draft)
        job.start()
    }

    internal fun ensureOptions() {
        if (!ui.online || !ui.fresh || ui.selected == null) return
        if (optionsCheckedAt?.let { it.elapsedNow() < 1.minutes } == true) {
            ui = ui.copy(optionsStatus = OptionsStatus.READY)
        } else refreshOptions()
    }

    fun refreshOptions() {
        val chat = ui.selected ?: return
        val client = remote ?: return
        val live = connectedScope ?: return
        if (!ui.online || !ui.fresh || ui.sending == Action.SET_OPTION || ui.optionsStatus == OptionsStatus.LOADING) return
        val destination = target.value
        optionsJob?.cancel()
        optionsCheckedAt = null
        ui = ui.copy(optionsStatus = OptionsStatus.LOADING)
        optionsJob = live.launch {
            val settings = try {
                Reply.options(client.call(Request.options(chat)), chat)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                ensureActive()
                if (error is ServerError && error.code == "unauthorized") throw error
                if (ui.online && target.value == destination) {
                    val unsupported = error is ServerError && error.code in setOf("unsupported", "invalid")
                    ui = ui.copy(optionsStatus = if (unsupported) OptionsStatus.UNSUPPORTED else OptionsStatus.ERROR)
                }
                return@launch
            }
            ensureActive()
            if (ui.online && target.value == destination) {
                optionsCheckedAt = clock.markNow()
                ui = ui.copy(options = settings, optionsStatus = OptionsStatus.READY)
            }
        }
    }

    fun setOption(id: String, value: String) {
        val chat = ui.selected ?: return
        if (!ui.idle || ui.optionsStatus != OptionsStatus.READY) return
        val setting = ui.options.singleOrNull { it.id == id } ?: return
        if (setting.value == value || setting.options.none { it.value == value }) return
        optionsJob?.cancel()
        optionsCheckedAt = null
        mutate(Action.SET_OPTION, Request.setOption(chat, id, value)) { reply ->
            val settings = Reply.options(reply, chat)
            val checkedAt = clock.markNow()
            if (ui.selected == chat) {
                optionsCheckedAt = checkedAt
                ui = ui.copy(options = settings, optionsStatus = OptionsStatus.READY)
            } else recent.changed(chat, settings, checkedAt)
        }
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

    internal suspend fun toolDetail(chat: String, watch: String, row: String): ToolDetail {
        val client = remote ?: throw ServerError("unavailable")
        if (ui.selected != chat || !ui.online || !ui.fresh) throw ServerError("stale")
        val destination = target.value
        val result = client.call(Request.toolDetail(chat, watch, row))
        currentCoroutineContext().ensureActive()
        if (client !== remote || target.value != destination || !ui.online || !ui.fresh) throw ServerError("stale")
        return Reply.toolDetail(result, chat, watch, row)
    }

    internal suspend fun folders(parent: String?): ProjectFolders {
        val client = remote ?: throw ServerError("unavailable")
        if (!ui.online || !ui.supportsFolders) throw ServerError("unsupported")
        val result = client.call(Request.folders(parent))
        currentCoroutineContext().ensureActive()
        if (client !== remote) throw ServerError("unavailable")
        return Reply.folders(result, parent)
    }

    internal fun createProject(parent: ProjectFolderRef, name: String) {
        if (!ui.supportsFolders || !ui.supportsCreateProject) return
        val clean = name.trim()
        if (!validFolderName(clean)) return
        createInProject(null, clean, Request.createProject(parent.id, clean))
    }

    internal fun openFolder(folder: ProjectFolderRef) {
        if (ui.supportsFolders) createInProject(folder.id, folder.name)
    }

    fun create(project: String? = null) {
        if (project != null && ui.chats.none { it.project == project }) return
        createInProject(project)
    }

    private fun createInProject(
        project: String?, folderName: String? = null, request: JsonObject = Request.create(project),
    ) {
        if (!ui.actionable || ui.selected != null && !directoryOpen.value) return
        val destination = target.value
        mutate(Action.CREATE, request) {
            val chat = Reply.created(it)
            if (target.value != destination) return@mutate
            val existing = project?.let { id -> ui.chats.firstOrNull { it.project == id } }
            val name = folderName ?: existing?.workspace
            if (name != null && ui.chats.none { it.id == chat }) {
                // The drawer refresh can arrive later than the new session's first snapshot.
                val draft = ChatSummary(chat, "Новый чат", name, false, 0, 0L, project, existing?.hue)
                ui = ui.copy(chats = listOf(draft) + ui.chats)
            }
            select(chat)
        }
    }

    fun send(confirmed: Boolean = false) {
        val chat = ui.selected ?: return
        val draft = drafts[chat] ?: return
        if (editing.value != null || draft.unconfirmed && !confirmed) return
        val text = draft.text
        val revision = draft.revision
        val files = draft.files
        if (!ui.canSend || text.isBlank() && files.isEmpty()) return
        if (text.encodeToByteArray().size > MAX_TEXT) {
            notice("Слишком длинное сообщение. Лимит — 32 000 байт.")
            return
        }
        draft.unconfirmed = true
        showDraft(chat, draft)
        mutate(Action.SEND, call = { client ->
            if (files.isEmpty()) client.call(Request.send(chat, text)) else withContext(io) {
                val frame = Request.sendFiles(chat, text, files)
                try {
                    ensureActive()
                    client.callBinary(frame)
                } finally {
                    frame.fill(0)
                }
            }
        }, rejected = {
            draft.unconfirmed = false
            if (drafts[chat] === draft) showDraft(chat, draft)
        }) {
            if (drafts[chat] === draft) {
                if (draft.revision == revision) draft.text = ""
                draft.files = draft.files.filterNot { it in files }
                draft.unconfirmed = false
                showDraft(chat, draft)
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

    private fun mutate(action: Action, request: JsonObject, success: (JsonObject) -> Unit) =
        mutate(action, call = { it.call(request) }, success = success)

    private fun mutate(
        action: Action, call: suspend (Remote) -> JsonObject,
        rejected: () -> Unit = {}, success: (JsonObject) -> Unit,
    ) {
        val client = remote ?: return
        val live = connectedScope ?: return
        if (!ui.actionable || !live.isActive) return
        ui = ui.copy(sending = action, notice = null)
        live.launch {
            try {
                val reply = call(client)
                ensureActive()
                if (!ui.online) return@launch
                if (action != Action.CREATE && action != Action.SET_OPTION) Reply.expect(reply, "ok")
                success(reply)
                ui = ui.copy(sending = null)
                if (action == Action.SET_OPTION && ui.optionsStatus == OptionsStatus.IDLE) ensureOptions()
            } catch (_: ProtocolError) {
                // A malformed ACK does not prove whether the action ran.
                throw java.io.IOException()
            } catch (error: ServerError) {
                if (error.code == "unauthorized" || error.code == "unavailable") throw error
                if (!ui.online) return@launch
                rejected()
                ui = ui.copy(sending = null, notice = error.description)
                if (error.code in setOf("stale", "busy", "not_found")) {
                    prompt(null)
                    refresh()
                } else if (action == Action.SET_OPTION) refreshOptions()
            }
        }
    }
}
