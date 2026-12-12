package dev.proteus.remote

/** There is one row per session. An active chat waiting for a reply belongs
 * to the reply queue, independently of how many approvals it contains. */
internal enum class ChatFilter(val title: String) {
    ALL("Все"), PENDING("Ждут ответа"), RUNNING("В работе");

    fun matches(row: ChatSummary) = when (this) {
        ALL -> true
        PENDING -> row.pending > 0
        RUNNING -> row.running && row.pending == 0
    }
}

internal class Directory(rows: List<ChatSummary>, search: String, filter: ChatFilter) {
    private val matching = search.trim().let { query ->
        if (query.isEmpty()) rows else rows.filter {
            it.title.contains(query, true) || it.workspace.contains(query, true)
        }
    }
    val pending = matching.count(ChatFilter.PENDING::matches)
    val running = matching.count(ChatFilter.RUNNING::matches)
    // If the last question was answered, return to all chats, including on a
    // remote refresh. An invisible empty filter should never trap navigation.
    val visible = if (count(filter) == 0) ChatFilter.ALL else filter
    val groups = matching.filter(visible::matches)
        .sortedByDescending { it.updated }
        .groupBy { it.project ?: "legacy:${it.workspace}" }

    fun count(filter: ChatFilter) = when (filter) {
        ChatFilter.ALL -> matching.size
        ChatFilter.PENDING -> pending
        ChatFilter.RUNNING -> running
    }
}
