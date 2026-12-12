package dev.proteus.remote

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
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
            secondaryContainer = button, onSecondaryContainer = foreground,
            tertiary = if (dark) Color(0xFF68D994) else Color(0xFF187441),
            onTertiary = background,
            tertiaryContainer = if (dark) Color(0xFF423521) else Color(0xFFFFF2CF),
            onTertiaryContainer = if (dark) Color(0xFFFFDA9B) else Color(0xFF704608),
            background = background, onBackground = foreground,
            surface = background, onSurface = foreground, surfaceTint = Color.Transparent,
            surfaceContainerLowest = color("title_bar.background"),
            surfaceContainerLow = panel, surfaceContainer = muted,
            surfaceContainerHigh = button,
            surfaceContainerHighest = if (dark) color("input.background") else button,
            surfaceVariant = muted, onSurfaceVariant = color("muted.foreground"),
            outline = color("muted.foreground"), outlineVariant = color("border"),
            error = if (dark) Color(0xFFFF8987) else Color(0xFFB3261E),
            onError = background, inversePrimary = link,
            inverseSurface = foreground, inverseOnSurface = background,
        )
    }
}

internal val LocalOpenAppearance = staticCompositionLocalOf<() -> Unit> { {} }

@Composable
internal fun DesktopTheme(content: @Composable () -> Unit) {
    val context = LocalContext.current
    val preferences = remember { context.getSharedPreferences("appearance", Context.MODE_PRIVATE) }
    var chosen by remember { mutableStateOf(Appearance.fromSetting(preferences.getString("palette", null))) }
    var show by remember { mutableStateOf(false) }
    val resources = LocalResources.current
    val palettes = remember(resources) {
        resources.openRawResource(R.raw.proteus_themes).bufferedReader().use { desktopColors(it.readText()) }
    }
    val dark = isSystemInDarkTheme()
    val current = chosen.resolved(dark)
    val view = LocalView.current
    SideEffect {
        (context as? MainActivity)?.let {
            WindowCompat.getInsetsController(it.window, view).apply {
                isAppearanceLightStatusBars = current == Appearance.LIGHT
                isAppearanceLightNavigationBars = current == Appearance.LIGHT
            }
        }
    }
    val shape = RoundedCornerShape(10.dp)
    MaterialTheme(
        colorScheme = palettes.getValue(current),
        shapes = Shapes(
            extraSmall = RoundedCornerShape(6.dp), small = RoundedCornerShape(8.dp),
            medium = shape, large = RoundedCornerShape(12.dp), extraLarge = RoundedCornerShape(16.dp),
        ),
    ) {
        CompositionLocalProvider(LocalOpenAppearance provides { show = true }) { content() }
        if (show) {
            AlertDialog(
                onDismissRequest = { show = false }, title = { Text("Тема") },
                containerColor = MaterialTheme.colorScheme.surfaceContainer,
                text = {
                    Column {
                        Appearance.entries.forEach { item ->
                            val colors = palettes.getValue(item.resolved(dark))
                            Row(
                                Modifier.fillMaxWidth().heightIn(min = 52.dp)
                                    .selectable(chosen == item, role = Role.RadioButton) {
                                        chosen = item
                                        preferences.edit { putString("palette", item.name) }
                                        show = false
                                    },
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                RadioButton(selected = chosen == item, onClick = null)
                                Spacer(Modifier.width(12.dp))
                                Text(item.label, Modifier.weight(1f))
                                Row(Modifier.background(colors.surface, shape).padding(6.dp), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
                                    listOf(colors.primary, colors.secondary, colors.tertiary).forEach {
                                        Box(Modifier.size(9.dp).background(it, RoundedCornerShape(2.dp)))
                                    }
                                }
                            }
                        }
                    }
                },
                confirmButton = { TextButton({ show = false }) { Text("Закрыть") } },
            )
        }
    }
}
