package dev.proteus.remote

import kotlin.time.TimeMark

// The selected chat lives in ClientState. Keep only inactive, read-only previews
// here, never draft attachments, prompts or a reference to the connection.
internal class RecentChats(
    private val limit: Int = 8,
    private val budget: Long = 8L * 1024 * 1024,
) {
    data class Preview(
        val thread: ChatState,
        val options: List<SessionSetting>,
        val checkedAt: TimeMark?,
    ) {
        // Estimate retained UTF-16 text plus per-row overhead, without allocating
        // encoded copies of messages. Protocol frames can be up to 4 MiB each.
        val bytes = 2L * (thread.chat.length + thread.title.length) +
            thread.messages.sumOf { row ->
                256L + 2L * (row.id.length + row.role.length + row.text.length +
                    row.toolName.orEmpty().length + row.toolStatus.orEmpty().length +
                    row.toolLayout?.chain.orEmpty().length + row.toolLayout?.parent.orEmpty().length +
                    row.toolLayout?.watch.orEmpty().length + row.turn?.model.orEmpty().length)
            } + options.sumOf { field ->
                128L + 2L * (field.id.length + field.name.length + field.value.length) +
                    field.options.sumOf { option ->
                        128L + 2L * (option.value.length + option.name.length +
                            option.description.orEmpty().length + option.group.orEmpty().length)
                    }
            }
    }

    private val previews = linkedMapOf<String, Preview>()

    fun clear() = previews.clear()

    fun take(chat: String) = previews.remove(chat)

    fun put(preview: Preview) {
        if (preview.bytes > budget) return
        previews[preview.thread.chat] = preview
        while (previews.size > limit || previews.values.sumOf { it.bytes } > budget) {
            previews.remove(previews.keys.first())
        }
    }

    fun changed(chat: String, options: List<SessionSetting>, checkedAt: TimeMark) {
        // A set_option reply may arrive after navigation. Do not resurrect
        // an evicted or missing session just to remember its settings.
        val preview = take(chat) ?: return
        put(preview.copy(options = options, checkedAt = checkedAt))
    }

    fun expireOptions() {
        previews.replaceAll { _, preview -> preview.copy(checkedAt = null) }
    }
}

internal fun ChatState.preview() = copy(
    requests = emptyList(), runId = null, older = null,
    messages = if (messages.none { it.streaming }) messages
    else messages.map { if (it.streaming) it.copy(streaming = false) else it },
)
