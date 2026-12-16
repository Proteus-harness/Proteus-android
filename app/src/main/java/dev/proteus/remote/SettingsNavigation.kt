package dev.proteus.remote

internal enum class SettingsPage(val title: String, val parent: SettingsPage? = null) {
    ROOT("Настройки"),
    APPEARANCE("Оформление", ROOT),
    THEMES("Темы", APPEARANCE),
    SESSIONS("Чаты", ROOT),
    CONNECTION("Подключение", ROOT),
}

// An outgoing page is still composed during Crossfade. Its callbacks cannot
// act on the succeeding visit, including a fast return to the same page.
internal class SettingsVisit(val page: SettingsPage = SettingsPage.ROOT) {
    fun owns(source: SettingsVisit?) = source === this

    fun open(source: SettingsVisit?, child: SettingsPage): SettingsVisit =
        if (owns(source) && child.parent == page) SettingsVisit(child) else this

    fun back(source: SettingsVisit?): SettingsVisit? =
        if (owns(source)) page.parent?.let(::SettingsVisit) else this

    companion object {
        fun restore(saved: Any): SettingsVisit? = when (saved) {
            is SettingsPage -> SettingsVisit(saved) // Former rememberSaveable state.
            is String -> SettingsPage.entries.firstOrNull { it.name == saved }?.let(::SettingsVisit)
            else -> null
        }
    }
}
