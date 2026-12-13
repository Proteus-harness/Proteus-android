package dev.proteus.remote

import android.content.SharedPreferences
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.core.content.edit

internal enum class ToolVisibility(val title: String) {
    HIDDEN("Скрывать"), COMPACT("Кратко"), EXPANDED("Подробно")
}

internal enum class TextScale(val percent: Int) {
    SMALL(90), NORMAL(100), LARGE(115), EXTRA_LARGE(130)
}

internal const val GRAPHITE_ID = "proteus-graphite"
internal const val SLATE_ID = "proteus-slate"

// Stable IDs are independent of the labels in the picker.
internal val mobileThemes = buildMap {
    put(AppTheme.OpenCode.id, AppTheme.OpenCode.title)
    put(GRAPHITE_ID, "Proteus Graphite")
    put(SLATE_ID, "Proteus Slate")
    AppTheme.entries.forEach { put(it.id, it.title) }
}

internal fun themesMatching(query: String): Map<String, String> {
    val term = query.trim()
    return mobileThemes.filter { (id, name) ->
        name.contains(term, ignoreCase = true) || id.contains(term, ignoreCase = true)
    }
}

/** Only device preferences. No server address, credentials, messages or draft state. */
@Immutable
internal data class MobileSettings(
    val theme: String = AppTheme.OpenCode.id,
    val mode: AppearanceColorScheme = AppearanceColorScheme.System,
    val textScale: TextScale = TextScale.NORMAL,
    val highContrast: Boolean = false,
    val returnKeySends: Boolean = false,
    val autoScroll: Boolean = true,
    val tools: ToolVisibility = ToolVisibility.COMPACT,
    val groupByProject: Boolean = true,
    val showProjectIcons: Boolean = true,
    val showTimestamps: Boolean = true,
    val keepScreenOn: Boolean = false,
) {
    fun values(): Map<String, Any> = mapOf(
        "theme" to theme,
        "mode" to mode.rawValue,
        "textScale" to textScale.percent,
        "highContrast" to highContrast,
        "returnKeySends" to returnKeySends,
        "autoScroll" to autoScroll,
        "tools" to tools.name,
        "groupByProject" to groupByProject,
        "showProjectIcons" to showProjectIcons,
        "showTimestamps" to showTimestamps,
        "keepScreenOn" to keepScreenOn,
    )

    companion object {
        fun read(values: Map<String, *>): MobileSettings {
            val defaults = MobileSettings()
            // The former picker saved a palette and brightness as one choice.
            val (oldTheme, oldMode) = when (values["palette"]) {
                "GRAPHITE" -> GRAPHITE_ID to AppearanceColorScheme.Dark
                "SLATE" -> SLATE_ID to AppearanceColorScheme.Dark
                "LIGHT" -> GRAPHITE_ID to AppearanceColorScheme.Light
                "SYSTEM" -> GRAPHITE_ID to AppearanceColorScheme.System
                else -> defaults.theme to defaults.mode
            }
            return MobileSettings(
                theme = (values["theme"] as? String)?.takeIf { it in mobileThemes } ?: oldTheme,
                mode = AppearanceColorScheme.entries.find { it.rawValue == values["mode"] } ?: oldMode,
                textScale = TextScale.entries.find { it.percent == values["textScale"] } ?: defaults.textScale,
                highContrast = values["highContrast"] as? Boolean ?: defaults.highContrast,
                returnKeySends = values["returnKeySends"] as? Boolean ?: defaults.returnKeySends,
                autoScroll = values["autoScroll"] as? Boolean ?: defaults.autoScroll,
                tools = ToolVisibility.entries.find { it.name == values["tools"] } ?: defaults.tools,
                groupByProject = values["groupByProject"] as? Boolean ?: defaults.groupByProject,
                showProjectIcons = values["showProjectIcons"] as? Boolean ?: defaults.showProjectIcons,
                showTimestamps = values["showTimestamps"] as? Boolean ?: defaults.showTimestamps,
                keepScreenOn = values["keepScreenOn"] as? Boolean ?: defaults.keepScreenOn,
            )
        }
    }
}

internal class MobileSettingsStore(private val preferences: SharedPreferences) {
    fun read() = MobileSettings.read(preferences.all)

    fun write(settings: MobileSettings) {
        preferences.edit {
            for ((key, value) in settings.values()) {
                when (value) {
                    is String -> putString(key, value)
                    is Boolean -> putBoolean(key, value)
                    is Int -> putInt(key, value)
                    else -> error("Unknown preference type for $key")
                }
            }
            remove("palette")
        }
    }
}

internal val LocalOpenSettings = staticCompositionLocalOf<() -> Unit> { {} }
internal val LocalAppSettings = compositionLocalOf { MobileSettings() }
internal val LocalSetGroupByProject = staticCompositionLocalOf<(Boolean) -> Unit> { {} }
