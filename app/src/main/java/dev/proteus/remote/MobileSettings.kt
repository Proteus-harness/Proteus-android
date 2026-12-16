package dev.proteus.remote

import android.content.SharedPreferences
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.core.content.edit

internal enum class ToolVisibility(val title: String) {
    HIDDEN("Скрывать"), COMPACT("Цепочки"), EXPANDED("Развёрнуто")
}

internal enum class TextScale(val percent: Int) {
    SMALL(90), NORMAL(100), LARGE(115), EXTRA_LARGE(130)
}

internal enum class Corners(val dp: Int) {
    SQUARE(0), SLIGHT(6), NORMAL(14), ROUND(22)
}

internal enum class WidgetSize(val percent: Int) {
    COMPACT(85), NORMAL(100), LARGE(115), EXTRA_LARGE(130)
}

internal const val GRAPHITE_ID = "proteus-graphite"
internal const val SLATE_ID = "proteus-slate"

// Only actual Desktop palettes belong here. System brightness is a mode,
// and the light palette is shared by both selectable Proteus themes.
internal enum class Appearance(val label: String, val themeId: String? = null) {
    GRAPHITE("Proteus Graphite", GRAPHITE_ID),
    SLATE("Proteus Slate", SLATE_ID),
    LIGHT("Proteus Light"),
}

internal fun proteusVariant(id: String, dark: Boolean): Appearance? {
    val selected = Appearance.entries.find { it.themeId == id } ?: return null
    return if (dark) selected else Appearance.LIGHT
}

internal val mobileThemes = buildMap {
    Appearance.entries.forEach { palette -> palette.themeId?.let { put(it, palette.label) } }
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
    val theme: String = GRAPHITE_ID,
    val mode: AppearanceColorScheme = AppearanceColorScheme.Dark,
    val textScale: TextScale = TextScale.NORMAL,
    val corners: Corners = Corners.NORMAL,
    val widgetSize: WidgetSize = WidgetSize.NORMAL,
    val showTps: Boolean = true,
    val showModel: Boolean = true,
    val highContrast: Boolean = false,
    val returnKeySends: Boolean = false,
    val autoScroll: Boolean = true,
    val tools: ToolVisibility = ToolVisibility.COMPACT,
    val groupByProject: Boolean = true,
    val showProjectIcons: Boolean = true,
    val showTimestamps: Boolean = true,
    val keepScreenOn: Boolean = false,
) {
    val widgetScale get() = widgetSize.percent / 100f

    fun values(): Map<String, Any> = mapOf(
        "theme" to theme,
        "mode" to mode.rawValue,
        "textScale" to textScale.percent,
        "corners" to corners.dp,
        "widgetSize" to widgetSize.percent,
        "showTps" to showTps,
        "showModel" to showModel,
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
                corners = Corners.entries.find { it.dp == values["corners"] } ?: defaults.corners,
                widgetSize = WidgetSize.entries.find { it.percent == values["widgetSize"] } ?: defaults.widgetSize,
                showTps = values["showTps"] as? Boolean ?: defaults.showTps,
                showModel = values["showModel"] as? Boolean ?: defaults.showModel,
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

// A row only describes its own change. The save boundary supplies the latest state.
internal typealias UpdateMobileSettings = (MobileSettings.() -> MobileSettings) -> Unit

internal class MobileSettingsStore(private val preferences: SharedPreferences) {
    fun read() = MobileSettings.read(preferences.all)

    fun applyEdit(current: MobileSettings, edit: MobileSettings.() -> MobileSettings): MobileSettings {
        val next = current.edit()
        if (next == current) return current
        preferences.edit {
            for ((key, value) in next.values()) {
                when (value) {
                    is String -> putString(key, value)
                    is Boolean -> putBoolean(key, value)
                    is Int -> putInt(key, value)
                    else -> error("Unknown preference type for $key")
                }
            }
            remove("palette")
        }
        return next
    }
}

internal val LocalOpenSettings = staticCompositionLocalOf<() -> Unit> { {} }
internal val LocalAppSettings = compositionLocalOf { MobileSettings() }
internal val LocalSetGroupByProject = staticCompositionLocalOf<(Boolean) -> Unit> { {} }
