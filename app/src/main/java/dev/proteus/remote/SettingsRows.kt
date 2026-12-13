// Adapted from anomalyco/opencode-mobile, android/feature/settings/SettingsRows.kt (MIT).
package dev.proteus.remote

import androidx.compose.foundation.BorderStroke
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
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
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
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
            if (header != null) {
                Text(
                    header, style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp).semantics { heading() },
                )
            }
            Surface(
                color = LocalSettingsColors.current.card, contentColor = MaterialTheme.colorScheme.onSurface,
                shape = OpenCodeShape.card, border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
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
        Modifier.padding(start = if (inset) 56.dp else 16.dp),
        color = LocalSettingsColors.current.divider, thickness = 1.dp,
    )
}

@Composable
internal fun SettingsRowFrame(modifier: Modifier = Modifier, content: @Composable RowScope.() -> Unit) {
    Row(
        modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 16.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        verticalAlignment = Alignment.CenterVertically, content = content,
    )
}

@Composable
internal fun RowScope.SettingsRowText(title: String, summary: String? = null) {
    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Text(title, style = OpenCodeTextStyles.callout, fontWeight = FontWeight.Medium)
        if (summary != null) {
            Text(summary, style = OpenCodeTextStyles.footnote, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
internal fun SettingsRow(title: String, icon: ImageVector, summary: String? = null, click: () -> Unit) {
    SettingsRowFrame(Modifier.clickable(role = Role.Button, onClick = click)) {
        Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        SettingsRowText(title, summary)
    }
}

@Composable
internal fun SettingsToggleRow(title: String, checked: Boolean, change: (Boolean) -> Unit) {
    val colors = LocalSettingsColors.current
    SettingsRowFrame(Modifier.toggleable(checked, role = Role.Switch, onValueChange = change)) {
        SettingsRowText(title)
        Switch(
            checked, onCheckedChange = null,
            colors = SwitchDefaults.colors(
                checkedTrackColor = colors.selection, checkedThumbColor = colors.onSelection,
            ),
        )
    }
}

@Composable
internal fun <T> SettingsMenuRow(
    title: String, selection: T, options: List<T>, label: (T) -> String, select: (T) -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    SettingsRowFrame(Modifier.clickable(role = Role.Button) { expanded = true }) {
        SettingsRowText(title, label(selection))
        Box {
            Icon(Icons.Rounded.KeyboardArrowDown, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            DropdownMenu(expanded, onDismissRequest = { expanded = false }) {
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
        Modifier.padding(10.dp).fillMaxWidth().clip(OpenCodeShape.control)
            .background(scheme.surfaceContainerHighest).padding(3.dp).selectableGroup()
            .height(IntrinsicSize.Min),
    ) {
        for (option in AppearanceColorScheme.entries) {
            val active = selected == option
            Box(
                Modifier.weight(1f).heightIn(min = 48.dp).fillMaxHeight().clip(OpenCodeShape.control)
                    .then(if (active) Modifier.background(colors.selection) else Modifier)
                    .selectable(active, role = Role.RadioButton) { onSelect(option) }.padding(4.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    option.title, style = MaterialTheme.typography.labelLarge, textAlign = TextAlign.Center,
                    color = if (active) colors.onSelection else scheme.onSurface,
                )
            }
        }
    }
}
