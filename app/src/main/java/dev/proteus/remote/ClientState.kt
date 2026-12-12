package dev.proteus.remote

enum class Phase { LOADING, UNPAIRED, PAIRING, CONNECTING, READY, RECONNECTING, OFFLINE, FORGETTING }
enum class Action { CREATE, SEND, CANCEL, APPROVE, ANSWER }

data class ClientState(
    val phase: Phase = Phase.LOADING,
    val paired: Boolean = false,
    val route: Route = Route.UNKNOWN,
    val chats: List<ChatSummary> = emptyList(),
    val selected: String? = null,
    val thread: ChatState? = null,
    val fresh: Boolean = false,
    val draft: String = "",
    val sending: Action? = null,
    val notice: String? = null,
    val prompt: Pending? = null,
    val answers: Map<String, Answer> = emptyMap(),
    val cancelledRun: String? = null,
    val invitationPeer: String? = null,
) {
    val online get() = phase == Phase.READY
    val actionable get() = online && fresh && sending == null
    val canSend get() = actionable && thread != null && thread.runId == null && thread.requests.isEmpty()
    val canCancel get() = actionable && thread?.runId != null && thread.runId != cancelledRun

    fun withoutLiveData() = copy(
        fresh = false, route = Route.UNKNOWN, sending = null,
        notice = if (sending != null) INTERRUPTED else notice,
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
