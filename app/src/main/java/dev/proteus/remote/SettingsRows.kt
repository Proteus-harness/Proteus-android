// Adapted from anomalyco/opencode-mobile, android/feature/settings/SettingsRows.kt (MIT).
package dev.proteus.remote

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.foundation.border
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

internal val LocalSettingsColors = staticCompositionLocalOf<SettingsColors> {
    error("Settings rows need SettingsView")
}

internal fun LazyListScope.settingsSection(
    key: String,
    header: String? = null,
    footer: String? = null,
    rows: @Composable ColumnScope.() -> Unit,
) {
    item(key = key, contentType = "settings-section") {
        Column(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 6.dp)) {
            if (header != null) {
                Text(
                    header, style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.padding(start = 2.dp, bottom = 7.dp, top = 4.dp).semantics { heading() },
                )
            }
            Surface(
                color = LocalSettingsColors.current.card, contentColor = MaterialTheme.colorScheme.onSurface,
                shape = ProteusShape.card,
                modifier = Modifier.fillMaxWidth(),
            ) { Column(content = rows) }
            if (footer != null) {
                Text(
                    footer, style = OpenCodeTextStyles.footnote, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 8.dp),
                )
            }
        }
    }
}

@Composable
internal fun SettingsDivider(inset: Boolean = false) {
    HorizontalDivider(
        Modifier.padding(start = if (inset) 42.dp else 12.dp),
        color = LocalSettingsColors.current.divider, thickness = 0.5.dp,
    )
}

@Composable
internal fun SettingsRowFrame(modifier: Modifier = Modifier, content: @Composable RowScope.() -> Unit) {
    Row(
        modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = 12.dp, vertical = 5.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically, content = content,
    )
}

@Composable
internal fun RowScope.SettingsRowText(title: String, summary: String? = null) {
    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
        Text(title, style = MaterialTheme.typography.bodyMedium)
        if (summary != null) {
            Text(summary, style = OpenCodeTextStyles.footnote, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
internal fun SettingsRow(title: String, icon: Painter, summary: String? = null, click: () -> Unit) {
    SettingsRowFrame(Modifier.clickable(role = Role.Button, onClick = click)) {
        Icon(icon, contentDescription = null, modifier = Modifier.size(17.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        SettingsRowText(title, summary)
    }
}

@Composable
internal fun SettingsToggleRow(title: String, checked: Boolean, change: (Boolean) -> Unit) {
    val colors = LocalSettingsColors.current
    SettingsRowFrame(Modifier.toggleable(checked, role = Role.Switch, onValueChange = change)) {
        SettingsRowText(title)
        // The whole row is the switch. Its visual indicator follows the compact desktop control.
        val scheme = MaterialTheme.colorScheme
        val progress by animateFloatAsState(
            if (checked) 1f else 0f, animationSpec = tween(180), label = "settings-switch",
        )
        val track = lerp(scheme.onSurface.copy(alpha = 0.1f), colors.selection, progress)
        val thumb = lerp(scheme.onSurfaceVariant, colors.onSelection, progress)
        val shape = ProteusShape.control
        Box(
            Modifier.size(36.dp, 20.dp).background(track, shape)
                .border(0.75.dp, scheme.onSurfaceVariant.copy(alpha = 1f - progress), shape).padding(2.dp),
        ) {
            Box(Modifier.offset(x = 16.dp * progress).size(16.dp).background(thumb, shape))
        }
    }
}

@Composable
internal fun <T> SettingsMenuRow(
    title: String, selection: T, options: List<T>, label: (T) -> String, select: (T) -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    val angle by animateFloatAsState(if (expanded) 180f else 0f, tween(180), label = "settings-menu")
    // Let the selected value wrap below the title at large font scales.
    FlowRow(
        Modifier.fillMaxWidth().clickable(role = Role.Button) { expanded = true }
            .heightIn(min = 48.dp).padding(horizontal = 12.dp, vertical = 5.dp),
        horizontalArrangement = Arrangement.SpaceBetween, verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
        itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, Modifier.padding(end = 10.dp), style = MaterialTheme.typography.bodyMedium)
        Box {
            Row(Modifier.background(MaterialTheme.colorScheme.surfaceContainerHighest, ProteusShape.control)
                .padding(horizontal = 7.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(label(selection), style = MaterialTheme.typography.bodySmall)
                Icon(Icons.Rounded.KeyboardArrowDown, null, Modifier.size(14.dp).rotate(angle),
                    tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            DropdownMenu(expanded, onDismissRequest = { expanded = false }, shape = ProteusShape.card) {
                for (value in options) {
                    DropdownMenuItem(
                        text = { Text(label(value)) },
                        trailingIcon = { if (value == selection) Icon(Icons.Rounded.Check, null) },
                        onClick = { expanded = false; select(value) },
                    )
                }
            }
        }
    }
}

@Composable
internal fun AppearanceModes(selected: AppearanceColorScheme, onSelect: (AppearanceColorScheme) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val colors = LocalSettingsColors.current
    Row(
        Modifier.padding(6.dp).fillMaxWidth().clip(ProteusShape.control)
            .background(scheme.surfaceContainerHighest).padding(3.dp).selectableGroup()
            .height(IntrinsicSize.Min),
    ) {
        for (option in AppearanceColorScheme.entries) {
            val active = selected == option
            val fill by animateColorAsState(
                if (active) colors.selection else colors.selection.copy(alpha = 0f),
                animationSpec = tween(180), label = "mode-background",
            )
            val text by animateColorAsState(
                if (active) colors.onSelection else scheme.onSurface,
                animationSpec = tween(180), label = "mode-text",
            )
            Box(
                Modifier.weight(1f).heightIn(min = 48.dp).fillMaxHeight().clip(ProteusShape.control)
                    .background(fill)
                    .selectable(active, role = Role.RadioButton) { onSelect(option) }.padding(4.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    option.title, style = MaterialTheme.typography.labelLarge, textAlign = TextAlign.Center,
                    color = text,
                )
            }
        }
    }
}
