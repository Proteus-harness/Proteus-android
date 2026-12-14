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

// Adapted from OpenCode Android's DrawerListModel and SessionDirectory (MIT).
// Project identity comes from Desktop. Duplicate display names must stay separate.
internal val ChatSummary.groupKey: String get() = project ?: "legacy:$workspace"
internal val ChatSummary.projectName: String get() = workspace.ifBlank { "Без проекта" }
internal val ChatSummary.displayTitle: String get() = title.ifBlank { "Новый чат" }

internal class Directory(
    rows: List<ChatSummary>,
    search: String,
    filter: ChatFilter,
    projectKey: String? = null,
) {
    val project = projectKey?.let { key -> rows.firstOrNull { it.groupKey == key } }
    private val scoped = if (project == null) rows else rows.filter { it.groupKey == projectKey }
    private val matching = search.trim().let { query ->
        if (query.isEmpty()) scoped else scoped.filter {
            it.displayTitle.contains(query, true) || it.projectName.contains(query, true)
        }
    }
    val pending = matching.count(ChatFilter.PENDING::matches)
    val running = matching.count(ChatFilter.RUNNING::matches)
    // If the last question was answered, return to all chats, including on a
    // remote refresh. An invisible empty filter should never trap navigation.
    val visible = if (count(filter) == 0) ChatFilter.ALL else filter
    val recent = matching.filter(visible::matches).sortedByDescending { it.updated }
    val groups = recent.groupBy { it.groupKey }

    // Search and action queues show every match. Only a project overview is shortened.
    val previewLimit = if (project == null && search.isBlank() && visible == ChatFilter.ALL) 5 else Int.MAX_VALUE

    fun count(filter: ChatFilter) = when (filter) {
        ChatFilter.ALL -> matching.size
        ChatFilter.PENDING -> pending
        ChatFilter.RUNNING -> running
    }
}
