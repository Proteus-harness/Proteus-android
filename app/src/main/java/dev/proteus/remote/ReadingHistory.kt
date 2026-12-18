package dev.proteus.remote

// A reader opts in to a prefix. It belongs to one watch only and never
// enters the preview cache, a saved draft, or a full replacement frame.
data class ReadingHistory(
    val messages: List<Message>,
    val older: HistoryCursor?,
    val clipped: Boolean,
) {
    internal fun advance(old: ChatState?, next: ChatState): ReadingHistory? {
        val previous = old?.older ?: return null
        if (old.chat != next.chat || !previous.sameView(next.older)) return null
        if (previous.before == next.older?.before) return this
        // The 100-row window slides as new steps arrive. Keep displaced rows
        // only up to the shared anchor; queued entries are never history.
        val anchor = next.messages.firstOrNull { !it.id.startsWith("queued-") }?.id ?: return null
        val moved = old.messages.indexOfFirst { it.id == anchor }
        if (moved >= 0) {
            val displaced = old.messages.take(moved).filterNot { it.id.startsWith("queued-") }
                .map { it.copy(toolLayout = it.toolLayout?.copy(watch = null)) }
            return if (displaced.isEmpty()) this else copy(messages = messages + displaced)
        }
        // If a smaller queue freed space, the tail can also grow backwards.
        val overlap = messages.indexOfLast { it.id == anchor }
        return if (overlap < 0) null else copy(messages = messages.take(overlap))
    }
}
