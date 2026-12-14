package dev.proteus.remote

import android.content.Context
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.unit.Density
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat
import kotlinx.serialization.json.*

internal enum class Appearance(val label: String) {
    GRAPHITE("Proteus Graphite"),
    SLATE("Proteus Slate"),
    LIGHT("Proteus Light"),
    SYSTEM("Как в системе");

    fun resolved(dark: Boolean) = when (this) {
        SYSTEM -> if (dark) GRAPHITE else LIGHT
        else -> this
    }

    companion object {
        fun fromSetting(setting: String?) = entries.find { it.name == setting } ?: GRAPHITE
    }
}

// Only opaque color roles used by mobile controls are resolved. Named values
// below match the neutral scale in Desktop's gpui-component default-colors.
internal fun desktopColors(source: String): Map<Appearance, ColorScheme> {
    val all = Json.parseToJsonElement(source).jsonObject.getValue("themes").jsonArray
        .associate { it.jsonObject.getValue("name").jsonPrimitive.content to it.jsonObject }
    return Appearance.entries.filterNot { it == Appearance.SYSTEM }.associateWith { theme ->
        val data = all.getValue(theme.label)
        val dark = data.getValue("mode").jsonPrimitive.content == "dark"
        val roles = data.getValue("colors").jsonObject
        fun color(role: String): Color {
            val raw = roles.getValue(role).jsonPrimitive.content
            val rgb = when (raw) {
                "white" -> "ffffff"
                "neutral-400" -> "a3a3a3"
                "neutral-600" -> "525252"
                "neutral-950" -> "0a0a0a"
                else -> raw.removePrefix("#")
            }
            require(rgb.length == 6) { "Unexpected color in ${theme.label} / $role" }
            return Color(0xff000000L or rgb.toLong(16))
        }

        val background = color("background")
        val foreground = color("foreground")
        val muted = color("muted.background")
        val panel = color("sidebar.background")
        val button = color("button.background")
        val link = color("link")
        val primary = color("primary.background")
        val primaryText = color("primary.foreground")
        val base = if (dark) darkColorScheme() else lightColorScheme()
        base.copy(
            primary = primary, onPrimary = primaryText,
            primaryContainer = button, onPrimaryContainer = foreground,
            secondary = link, onSecondary = background,
            secondaryContainer = color("slider.background"), onSecondaryContainer = foreground,
            tertiary = if (dark) Color(0xFF68D994) else Color(0xFF187441),
            onTertiary = background,
            tertiaryContainer = if (dark) Color(0xFF423521) else Color(0xFFFFF2CF),
            onTertiaryContainer = if (dark) Color(0xFFFFDA9B) else Color(0xFF704608),
            background = background, onBackground = foreground,
            surface = background, onSurface = foreground, surfaceTint = Color.Transparent,
            surfaceContainerLowest = color("title_bar.background"),
            surfaceContainerLow = panel, surfaceContainer = muted,
            surfaceContainerHigh = button,
            surfaceContainerHighest = color("input.background"),
            surfaceVariant = muted, onSurfaceVariant = color("muted.foreground"),
            outline = color("muted.foreground"), outlineVariant = color("border"),
            error = if (dark) Color(0xFFFF8987) else Color(0xFFB3261E),
            onError = background, inversePrimary = link,
            inverseSurface = foreground, inverseOnSurface = background,
        )
    }
}

internal fun proteusVariant(id: String, dark: Boolean): Appearance? = when (id) {
    GRAPHITE_ID -> if (dark) Appearance.GRAPHITE else Appearance.LIGHT
    SLATE_ID -> if (dark) Appearance.SLATE else Appearance.LIGHT
    else -> null
}

@Immutable
internal data class SettingsColors(
    val canvas: Color,
    val card: Color,
    val selection: Color,
    val onSelection: Color,
    val divider: Color,
)

@Composable
internal fun DesktopTheme(ui: ClientState, client: ClientSession, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val store = remember(context) {
        MobileSettingsStore(context.getSharedPreferences("appearance", Context.MODE_PRIVATE))
    }
    var settings by remember(store) { mutableStateOf(store.read()) }
    var show by rememberSaveable { mutableStateOf(false) }
    val resources = LocalResources.current
    val palettes = remember(resources) {
        resources.openRawResource(R.raw.proteus_themes).bufferedReader().use { desktopColors(it.readText()) }
    }
    val dark = settings.mode.resolveIsDark(isSystemInDarkTheme())
    val (scheme, groups) = remember(settings.theme, settings.highContrast, dark, palettes) {
        val desktop = proteusVariant(settings.theme, dark)
        if (desktop != null) {
            val base = palettes.getValue(desktop)
            val colors = if (settings.highContrast) {
                base.copy(onSurfaceVariant = base.onSurface, outlineVariant = base.outline)
            } else base
            colors to SettingsColors(
                colors.surface, colors.surfaceContainer, colors.primary, colors.onPrimary, colors.outlineVariant,
            )
        } else {
            val theme = AppTheme.fromRawValue(settings.theme) ?: AppTheme.OpenCode
            val colors = OpenCodeColors.resolve(theme, dark, settings.highContrast)
            colors.toColorScheme() to SettingsColors(
                colors.groupedCanvas, colors.groupedCard, colors.selection, colors.onSelection, colors.rowDivider,
            )
        }
    }
    val view = LocalView.current
    SideEffect {
        (context as? MainActivity)?.let {
            WindowCompat.getInsetsController(it.window, view).apply {
                isAppearanceLightStatusBars = !dark
                isAppearanceLightNavigationBars = !dark
            }
        }
    }
    val keepAwake = settings.keepScreenOn && ui.online && ui.thread?.runId != null
    DisposableEffect(view, keepAwake) {
        val previous = view.keepScreenOn
        if (keepAwake) view.keepScreenOn = true
        onDispose { if (keepAwake) view.keepScreenOn = previous }
    }
    val density = LocalDensity.current
    val scaled = remember(density, settings.textScale) {
        Density(density.density, density.fontScale * settings.textScale.percent / 100f)
    }
    val focus = LocalFocusManager.current
    val open = remember(focus) { { focus.clearFocus(); show = true } }
    val update: (MobileSettings) -> Unit = remember(store) {
        { next ->
            if (settings != next) {
                store.write(next)
                settings = next
            }
        }
    }
    val group: (Boolean) -> Unit = remember(update) { { update(settings.copy(groupByProject = it)) } }
    CompositionLocalProvider(
        LocalSetGroupByProject provides group,
        LocalDensity provides scaled,
        LocalOpenSettings provides open,
        LocalAppSettings provides settings,
    ) {
        MaterialTheme(colorScheme = scheme, shapes = OpenCodeShapes, typography = OpenCodeTypography) {
            content()
            if (show) {
                SettingsView(
                    ui, client, settings, groups, palettes, dark,
                    update = update,
                    dismiss = { show = false },
                )
            }
        }
    }
}
