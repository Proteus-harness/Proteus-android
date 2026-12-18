package dev.proteus.remote

// No prompt, project name, file path, chat title or response reaches Android
// notifications. IDs stay in memory solely for detecting transitions.
internal data class BackgroundStatus(
    val phase: Phase,
    val paired: Boolean,
    val chat: String?,
    val running: Boolean,
    val pending: String?,
    val fresh: Boolean,
) {
    constructor(ui: ClientState) : this(
        ui.phase, ui.paired, ui.selected, ui.thread?.runId != null,
        ui.thread?.requests?.firstOrNull()?.id, ui.fresh && ui.online,
    )

    val retain get() = paired && phase in setOf(Phase.CONNECTING, Phase.READY, Phase.RECONNECTING)
    val description get() = when {
        phase == Phase.RECONNECTING -> "Восстанавливаем связь с ПК…"
        phase != Phase.READY -> "Подключение к ПК…"
        fresh && pending != null -> "Нужно ваше внимание"
        fresh && running -> "Работаю над ответом"
        else -> "Подключено к компьютеру"
    }

    fun alertAfter(previous: BackgroundStatus?): String? {
        if (!fresh || chat == null || previous?.chat != chat || !previous.fresh) return null
        return when {
            pending != null && pending != previous.pending -> "Нужно подтверждение или ответ"
            pending == null && !running && previous.running -> "Работа в чате завершена"
            else -> null
        }
    }
}
