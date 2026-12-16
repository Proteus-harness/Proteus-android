package dev.proteus.remote

import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** Keep the same anchor keys as older rows leave the visible window. */
internal data class TranscriptRow(
    val key: String, val message: Message?, val steps: List<Message> = emptyList(),
    val footer: TurnFooter? = null,
)

internal data class TurnFooter(val end: Message, val answer: List<String>) {
    fun caption(settings: MobileSettings, zone: ZoneId): String = buildList {
        if (settings.showTimestamps) end.timestampMs?.let {
            add(clock.format(Instant.ofEpochMilli(it).atZone(zone)))
        }
        if (settings.showTps) end.turn?.tps?.let { rate ->
            add(if (rate > 0 && rate < 0.05) "<0,1 TPS" else String.format(russian, "%.1f TPS", rate))
        }
        if (settings.showModel) end.turn?.model?.let { add(it) }
    }.joinToString("  ·  ")

    companion object {
        private val russian = Locale.forLanguageTag("ru")
        private val clock = DateTimeFormatter.ofPattern("HH:mm", Locale.ROOT)
    }
}

internal data class ThreadLayout(val heightDp: Int) {
    val compact get() = heightDp < 320
    val inlineStop get() = heightDp < 180
    // Keep model and reasoning one tap away, even before the first keystroke.
    // 48 dp controls below the field, with a 6 dp top inset.
    val composerReserveDp get() = if (inlineStop) 0 else 54
    val composerPaddingDp get() = if (compact) 4 else 8
    val composerLines get() = when {
        heightDp < 220 -> 1
        heightDp < 280 -> 2
        heightDp < 360 -> 3
        else -> 5
    }
    val pendingHeightDp get() = if (compact) 80 else 174
}

internal fun ClientState.runLabel(): String = when {
    cancelledRun != null || sending == Action.CANCEL -> "Останавливаем…"
    sending == Action.APPROVE -> "Отправляем решение…"
    sending == Action.ANSWER -> "Отправляем ответ…"
    else -> when (thread?.requests?.firstOrNull()) {
        is Pending.Approval -> "Нужно разрешение"
        is Pending.Input -> "Нужен ответ"
        is Pending.OnDesktop -> "Ждём ответа на ПК"
        null -> "В работе"
    }
}

private const val QUESTION_TOOL = "request_user_input"

internal enum class QuestionStatus(val label: String) {
    ANSWERED("Ответ на вопрос получен"),
    APPROVAL("Нужно разрешение задать вопрос"),
    WAITING("Ждём вашего ответа"),
    DENIED("В разрешении отказано"),
    CANCELLED("Вопрос отменён"),
    FAILED("Не удалось задать вопрос"),
}

internal fun Message.questionStatus(): QuestionStatus? {
    if (role != "tool" || !text.startsWith(QUESTION_TOOL)) return null
    return when (text.trim()) {
        "$QUESTION_TOOL · waiting_approval" -> QuestionStatus.APPROVAL
        "$QUESTION_TOOL · done", "$QUESTION_TOOL · completed" -> QuestionStatus.ANSWERED
        "$QUESTION_TOOL · approved", "$QUESTION_TOOL · waiting_input" -> QuestionStatus.WAITING
        "$QUESTION_TOOL · running", "$QUESTION_TOOL · pending" -> QuestionStatus.WAITING
        "$QUESTION_TOOL · blocked", "$QUESTION_TOOL · denied" -> QuestionStatus.DENIED
        "$QUESTION_TOOL · canceled", "$QUESTION_TOOL · cancelled" -> QuestionStatus.CANCELLED
        "$QUESTION_TOOL · failed", "$QUESTION_TOOL · error" -> QuestionStatus.FAILED
        else -> null // Never hide extra text, error details or unfamiliar tool states.
    }
}

internal val Pending.Approval.isQuestion get() = title.trim() == QUESTION_TOOL

// A preview is a convenience only. The approval dialog always shows the
// complete original action and detail, and decisions still use the pending ID.
internal fun Pending.Approval.questionPreview(): String? {
    if (!isQuestion || detail.length > MAX_REQUEST) return null
    val start = detail.indexOf('{')
    if (start < 0) return null
    val data = runCatching { Json.parseToJsonElement(detail.substring(start)) }.getOrNull() as? JsonObject
        ?: return null
    val questions = data["questions"] as? JsonArray ?: return null
    if (data.privateQuestion() || questions.any { it !is JsonObject || it.privateQuestion() }) return null
    val first = questions.firstOrNull() as? JsonObject ?: return null
    val text = first["question"] as? JsonPrimitive ?: return null
    return text.takeIf { it.isString }?.content?.trim()?.takeIf { it.isNotEmpty() }
}

private fun JsonObject.privateQuestion() = listOf("secret", "is_secret").any {
    containsKey(it) && get(it) != JsonPrimitive(false)
}

private fun String.usefulTitle() = trim().takeUnless {
    it.lowercase() in setOf("", "вопрос", "вопросы", "question", "questions", QUESTION_TOOL)
}

internal fun Question.visibleHeader(heading: String) = header.usefulTitle()?.takeUnless {
    it.equals(heading, ignoreCase = true) || it.equals(question.trim(), ignoreCase = true)
}

internal fun Pending.Input.heading(): String {
    val single = questions.singleOrNull()
    return title.usefulTitle()?.takeUnless { it == single?.question }
        ?: single?.header?.usefulTitle()?.takeUnless { it == single.question }
        ?: if (single == null) "Вопросы от Proteus" else "Вопрос от Proteus"
}

internal fun Pending.preview(): String = when (this) {
    is Pending.Approval -> if (isQuestion) questionPreview() ?: "Proteus хочет задать вопрос"
        else title.ifBlank { "Подтвердите действие" }
    is Pending.Input -> questions.firstOrNull()?.question?.trim()?.takeIf { it.isNotEmpty() } ?: heading()
    is Pending.OnDesktop -> "Ответьте на компьютере. Этот запрос недоступен на телефоне."
}

internal fun Message.detailText(): String {
    if (role != "tool") return text
    questionStatus()?.let { return it.label }
    val status = when (text.substringAfterLast(" · ", "")) {
        "approved" -> "разрешено"
        "waiting_approval" -> "нужно разрешение"
        "running" -> "в работе"
        "done", "completed" -> "готово"
        "canceled", "cancelled" -> "остановлено"
        "blocked", "denied" -> "отклонено"
        "failed", "error" -> "ошибка"
        else -> return text
    }
    return text.substringBeforeLast(" · ") + " · " + status
}

// Preserve remote order and stable identifiers when the desktop moves its 100-row window.
// Questions remain visible independently of the preference for activity summaries.
internal fun threadRows(
    messages: List<Message>, tools: ToolVisibility, completeTail: Boolean = false,
): List<TranscriptRow> = buildList {
    val occurrences = mutableMapOf<String, Int>()
    var steps: MutableList<Message>? = null
    var chainKey = ""

    fun flush() {
        val calls = steps ?: return
        add(TranscriptRow(chainKey, calls.first(), calls))
        steps = null
    }

    // Use the server's turn boundary, even if the last tool was folded or
    // hidden. On older peers, allow copying after a visible reply settles.
    val parts = mutableListOf<String>()
    var last: Message? = null
    fun finish() {
        flush()
        val end = last ?: return
        if (isNotEmpty() && last().message?.role != "user" && !end.streaming &&
            (end.turn != null || parts.isNotEmpty())) {
            this[lastIndex] = last().copy(footer = TurnFooter(end, parts.toList()))
        }
        parts.clear()
        last = null
    }

    for (message in messages) {
        if (message.role == "user") {
            if (!message.id.startsWith("queued-")) finish()
        } else {
            if (message.role == "assistant" && message.text.isNotBlank()) parts.add(message.text)
            last = message
        }
        // IDs can repeat even across a hidden and a visible row. Count both
        // before filtering so changing the view cannot steal a scroll anchor.
        val ordinal = occurrences[message.id] ?: 0
        occurrences[message.id] = ordinal + 1
        val groupable = message.role == "tool" &&
            message.toolName != QUESTION_TOOL && !message.text.startsWith("$QUESTION_TOOL · ")
        if (!groupable) {
            flush()
            add(TranscriptRow("$ordinal:${message.id}", message))
            if (message.turn != null) finish()
            continue
        }
        if (tools == ToolVisibility.HIDDEN) {
            if (message.turn != null) finish()
            continue
        }
        val layout = message.toolLayout
        // Missing layout is a legacy peer. Empty layout is an explicit solo call.
        if (layout?.chain != steps?.last()?.toolLayout?.chain) flush()
        val calls = steps ?: ArrayList<Message>().also {
            steps = it
            chainKey = "tools:$ordinal:${message.id}"
        }
        calls.add(message)
        if (message.turn != null) finish() else if (layout != null && layout.chain == null) flush()
    }
    if (completeTail) finish() else flush()
    add(TranscriptRow("bottom", null))
}

internal val Message.stepStatus get() = toolStatus ?: text.substringAfterLast(" · ", "")
internal val Message.stepFailed get() = stepStatus in setOf("failed", "error", "denied", "blocked")

internal fun Message.stepLabel(): String {
    val name = toolName ?: text.substringBeforeLast(" · ")
    return when (name) {
        "shell", "exec_command" -> "Команда"
        "write_stdin" -> "Ввод в терминал"
        "read_file", "read" -> "Чтение файла"
        "read_many_files" -> "Чтение файлов"
        "search", "grep", "find_files", "glob" -> "Поиск"
        "list_dir" -> "Список файлов"
        "apply_patch", "edit", "patch" -> "Изменение файлов"
        "write_file", "write" -> "Запись файла"
        "git_status" -> "Состояние Git"
        "git_diff" -> "Изменения Git"
        "update_plan" -> "Обновление плана"
        "web_fetch" -> "Загрузка страницы"
        "spawn_agent", "task" -> "Запуск агента"
        else -> name
    }
}

internal val Message.stepRunning get() = streaming || stepStatus in setOf("running", "approved", "pending")
internal val Message.callName get() = (toolName ?: text.substringBeforeLast(" · ")).let {
    if (it == "code_mode") "Code Mode" else it
}

internal fun List<Message>.chainStatus(): String = when {
    any { it.stepRunning } -> "running"
    any { it.stepStatus == "waiting_approval" } -> "waiting_approval"
    any { it.stepFailed } -> "failed"
    any { it.stepStatus !in setOf("done", "completed") } -> "interrupted"
    else -> "done"
}

internal fun List<Message>.chainTitle(open: Boolean): String {
    val active = if (!open) lastOrNull { it.stepRunning } else null
    return (active?.stepLabel() ?: "Инструменты") + " · $size"
}

// Match Desktop's indentation without reordering parallel calls.
internal data class CallRow(val call: Message, val index: Int, val depth: Int, val parents: List<Int>) {
    var childCount = 0
        private set

    fun addChild() { childCount++ }
}

internal fun callRows(steps: List<Message>): List<CallRow> {
    val byId = mutableMapOf<String, Int>()
    val result = ArrayList<CallRow>(steps.size)
    for ((index, call) in steps.withIndex()) {
        val parent = call.toolLayout?.parent?.let { byId[it] }?.let { result[it] }
        val parents = if (parent?.call?.toolName == "code_mode") parent.parents + parent.index
            else parent?.parents.orEmpty()
        // A visible child belongs to its nearest Code Mode ancestor,
        // even when one or more intervening calls are ordinary tools.
        if (parents.isNotEmpty()) result[parents.last()].addChild()
        result += CallRow(call, index, minOf((parent?.depth ?: -1) + 1, 4), parents)
        byId[call.id] = index
    }
    return result
}

// OpenCode TranscriptTimeStamps: centre the date when a new day opens, then
// show just the time on a return after an hour. No local clock substitutions.
internal fun threadTimestamps(messages: List<Message>, zone: ZoneId): Map<Message, String> {
    val date = DateTimeFormatter.ofPattern("d MMMM, HH:mm", Locale.forLanguageTag("ru"))
    val time = DateTimeFormatter.ofPattern("HH:mm", Locale.ROOT)
    var last: Long? = null
    var lastDay: java.time.LocalDate? = null
    return buildMap {
        for (message in messages) {
            val ms = message.timestampMs ?: continue
            if (message.role == "user") {
                val local = Instant.ofEpochMilli(ms).atZone(zone)
                val previous = last
                if (lastDay != local.toLocalDate()) {
                    put(message, date.format(local))
                } else if (previous != null && ms - previous >= 3_600_000L) {
                    put(message, time.format(local))
                }
                lastDay = local.toLocalDate()
            }
            last = ms
        }
    }
}
