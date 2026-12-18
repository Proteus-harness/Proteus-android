package dev.proteus.remote

enum class Phase { LOADING, UNPAIRED, PAIRING, CONNECTING, READY, RECONNECTING, OFFLINE, FORGETTING }
enum class Action { CREATE, SEND, CANCEL, APPROVE, ANSWER, SET_OPTION }
enum class OptionsStatus { IDLE, LOADING, READY, UNSUPPORTED, ERROR }

data class DeferredChoice(val setting: String, val value: String)

data class ClientState(
    val phase: Phase = Phase.LOADING,
    val paired: Boolean = false,
    val route: Route = Route.UNKNOWN,
    val chats: List<ChatSummary> = emptyList(),
    val selected: String? = null,
    val thread: ChatState? = null,
    val fresh: Boolean = false,
    val history: ReadingHistory? = null,
    val loadingHistory: Boolean = false,
    val draft: String = "",
    val attachments: List<Attachment> = emptyList(),
    val importing: Boolean = false,
    val unconfirmed: Boolean = false,
    val options: List<SessionSetting> = emptyList(),
    val optionsStatus: OptionsStatus = OptionsStatus.IDLE,
    val deferred: DeferredChoice? = null,
    val sending: Action? = null,
    val notice: String? = null,
    val prompt: Pending? = null,
    val answers: Map<String, Answer> = emptyMap(),
    val cancelledRun: String? = null,
    val invitationPeer: String? = null,
    val supportsFolders: Boolean = false,
    val supportsCreateProject: Boolean = false,
    internal val draftVisit: Long = 0,
) {
    val older get() = if (history == null) thread?.older else history.older
    val online get() = phase == Phase.READY
    val actionable get() = online && fresh && sending == null
    val idle get() = actionable && thread != null && thread.runId == null && thread.requests.isEmpty()
    // /send-async starts a new turn or joins the active turn's queue. Never
    // bypass a permission/input request or send while a stop is pending.
    val canSend get() = actionable && !importing && cancelledRun == null &&
        thread != null && thread.requests.isEmpty()
    val canChoose get() = actionable && thread != null && thread.requests.isEmpty() &&
        optionsStatus in setOf(OptionsStatus.READY, OptionsStatus.LOADING)
    val canPick get() = paired && selected != null && !importing && sending != Action.SEND
    val canCancel get() = actionable && thread?.runId != null && thread.runId != cancelledRun

    internal fun awaitingSnapshot() = copy(
        fresh = false, history = null, loadingHistory = false, thread = thread?.preview(), prompt = null, answers = emptyMap(),
        optionsStatus = OptionsStatus.IDLE, deferred = null,
    )

    fun withoutLiveData() = awaitingSnapshot().copy(
        route = Route.UNKNOWN, sending = null,
        notice = when {
            sending != null -> INTERRUPTED
            deferred != null -> "Отложенный выбор сброшен. Выберите модель заново."
            else -> notice
        },
    )

    companion object {
        const val INTERRUPTED = "Связь прервалась. Проверьте результат на компьютере или в чате перед повтором."
    }
}

data class Answer(val choices: List<String> = emptyList(), val free: Boolean = false, val text: String = "") {
    fun select(option: String, multiple: Boolean): Answer = when {
        !multiple -> Answer(listOf(option))
        option in choices -> copy(choices = choices - option)
        else -> copy(choices = choices + option)
    }

    fun selectFree(multiple: Boolean) =
        if (multiple) copy(free = !free) else Answer(free = true, text = text)

    fun values(question: Question): List<String> {
        if (!free && question.options.isNotEmpty()) return choices
        if (text.isBlank()) return emptyList()
        return (choices + text.trim()).distinct()
    }
}
