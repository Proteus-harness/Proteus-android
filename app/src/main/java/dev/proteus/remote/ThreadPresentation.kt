package dev.proteus.remote

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** The first row in the reversed list always represents the end of the thread.
 * Compose keeps the first visible key and its offset on a new snapshot. At the
 * end that key must never move. In history it belongs to the message being read. */
internal data class TranscriptRow(val key: String, val message: Message?)

internal fun transcriptRows(messages: List<Message>): List<TranscriptRow> {
    val occurrences = mutableMapOf<String, Int>()
    return buildList {
        for (message in messages) {
            // Remote IDs are opaque and can repeat. Avoid absolute indexes:
            // the desktop moves its 100-row window while a run is streaming.
            val ordinal = occurrences[message.id] ?: 0
            occurrences[message.id] = ordinal + 1
            add(TranscriptRow("$ordinal:${message.id}", message))
        }
        add(TranscriptRow("bottom", null))
    }.asReversed()
}

internal data class ThreadLayout(val heightDp: Int) {
    val compact get() = heightDp < 320
    val inlineStop get() = heightDp < 180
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
