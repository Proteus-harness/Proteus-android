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
    private val total: Int
    val pending: Int
    val running: Int
    val visible: ChatFilter
    val recent: List<ChatSummary>

    init {
        val query = search.trim()
        val matches = ArrayList<ChatSummary>()
        var waiting = 0
        var active = 0
        for (row in rows) {
            if (project != null && row.groupKey != projectKey) continue
            if (query.isNotEmpty() && !row.displayTitle.contains(query, true) && !row.projectName.contains(query, true)) continue
            matches.add(row)
            if (ChatFilter.PENDING.matches(row)) waiting++
            else if (ChatFilter.RUNNING.matches(row)) active++
        }
        total = matches.size
        pending = waiting
        running = active
        // An empty queue cannot trap navigation after a search or refresh.
        visible = if (count(filter) == 0) ChatFilter.ALL else filter
        if (visible != ChatFilter.ALL) matches.removeAll { !visible.matches(it) }
        matches.sortWith { a, b -> b.updated.compareTo(a.updated) }
        recent = matches
    }

    // A flat drawer and scoped project never ask for grouped rows.
    val groups by lazy { recent.groupBy { it.groupKey } }

    // Search and action queues show every match. Only a project overview is shortened.
    val previewLimit = if (project == null && search.isBlank() && visible == ChatFilter.ALL) 5 else Int.MAX_VALUE

    fun count(filter: ChatFilter) = when (filter) {
        ChatFilter.ALL -> total
        ChatFilter.PENDING -> pending
        ChatFilter.RUNNING -> running
    }
}
