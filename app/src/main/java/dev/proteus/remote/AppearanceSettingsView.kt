// Adapted from anomalyco/opencode-mobile, android/feature/settings/AppearanceSettingsView.kt (MIT).
package dev.proteus.remote

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

internal fun LazyListScope.appearanceSections(
    settings: MobileSettings,
    palettes: Map<Appearance, ColorScheme>,
    dark: Boolean,
    update: (MobileSettings) -> Unit,
    themes: () -> Unit,
) {
    settingsSection("mode", "Режим", "В режиме «Авто» оформление меняется вместе с Android.") {
        AppearanceModes(settings.mode) { update(settings.copy(mode = it)) }
    }
    settingsSection("theme") {
        SettingsRowFrame(Modifier.clickable(role = Role.Button, onClick = themes)) {
            SettingsRowText("Тема", mobileThemes[settings.theme])
            ThemeSwatchTile(settings.theme, palettes, dark)
        }
    }
    settingsSection("text", "Читаемость") {
        SettingsMenuRow("Размер текста", settings.textScale, TextScale.entries, { "${it.percent} %" }) {
            update(settings.copy(textScale = it))
        }
        SettingsDivider()
        SettingsToggleRow("Повышенный контраст", settings.highContrast) { update(settings.copy(highContrast = it)) }
    }
}

@Composable
internal fun ThemesSettingsView(
    settings: MobileSettings,
    palettes: Map<Appearance, ColorScheme>,
    dark: Boolean,
    update: (MobileSettings) -> Unit,
    back: () -> Unit,
) {
    var query by rememberSaveable { mutableStateOf("") }
    val options = remember(query) { themesMatching(query).entries.toList() }
    val compact = LocalConfiguration.current.screenHeightDp < 520 || LocalDensity.current.fontScale > 1.5f
    SettingsPageScaffold(
        title = "Темы", back = back,
        aboveList = {
            if (!compact && query.isEmpty() && WindowInsets.ime.getBottom(LocalDensity.current) == 0) {
                TranscriptPreview()
            }
            OutlinedTextField(
                value = query, onValueChange = { query = it }, singleLine = true,
                placeholder = { Text("Поиск темы") }, shape = OpenCodeShape.control,
                leadingIcon = { Icon(Icons.Rounded.Search, null) },
                trailingIcon = {
                    if (query.isNotEmpty()) {
                        IconButton(onClick = { query = "" }) { Icon(Icons.Rounded.Close, "Очистить поиск") }
                    }
                },
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp).fillMaxWidth(),
            )
        },
    ) {
        if (options.isEmpty()) {
            item { Text("Темы не найдены", Modifier.padding(24.dp), color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
        itemsIndexed(options, key = { _, item -> item.key }) { index, (id, title) ->
            val selected = settings.theme == id
            val top = if (index == 0) OpenCodeRadius.card else 0.dp
            val bottom = if (index == options.lastIndex) OpenCodeRadius.card else 0.dp
            val shape = RoundedCornerShape(top, top, bottom, bottom)
            Box(
                Modifier.padding(horizontal = 16.dp).fillMaxWidth().clip(shape)
                    .background(MaterialTheme.colorScheme.outlineVariant)
                    .padding(
                        start = 1.dp, end = 1.dp, top = if (index == 0) 1.dp else 0.dp,
                        bottom = if (index == options.lastIndex) 1.dp else 0.dp,
                    ).clip(shape).background(LocalSettingsColors.current.card),
            ) {
                Column {
                    SettingsRowFrame(
                        Modifier.selectable(selected, role = Role.RadioButton) { update(settings.copy(theme = id)) },
                    ) {
                        ThemeSwatchTile(id, palettes, dark)
                        SettingsRowText(title)
                        if (selected) {
                            Icon(Icons.Rounded.CheckCircle, null, tint = LocalSettingsColors.current.selection)
                        } else {
                            Box(Modifier.size(20.dp).border(1.5.dp, MaterialTheme.colorScheme.outline, CircleShape))
                        }
                    }
                    if (index < options.lastIndex) SettingsDivider()
                }
            }
        }
    }
}

@Composable
private fun ThemeSwatchTile(id: String, palettes: Map<Appearance, ColorScheme>, dark: Boolean) {
    val palette = proteusVariant(id, dark)?.let(palettes::getValue)
    val dots = if (palette == null) {
        val variant = ThemePalette.definition(requireNotNull(AppTheme.fromRawValue(id))).variant(dark)
        listOf(variant.swatchCanvas.color, variant.swatchAccent.color, variant.syntaxKeyword.color)
    } else listOf(palette.surface, palette.primary, palette.secondary)
    val knockout = LocalSettingsColors.current.card
    Box(Modifier.width(34.dp).height(29.dp), contentAlignment = Alignment.CenterStart) {
        dots.forEachIndexed { index, color ->
            Box(
                Modifier.offset(x = 8.5.dp * index).size(16.dp).background(knockout, CircleShape)
                    .padding(1.5.dp).background(color, CircleShape)
                    .border(0.5.dp, MaterialTheme.colorScheme.outline, CircleShape),
            )
        }
    }
}

@Composable
private fun TranscriptPreview() {
    val scheme = MaterialTheme.colorScheme
    Column(
        Modifier.fillMaxWidth().background(scheme.surface).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            "Как запустить тесты?", style = OpenCodeTextStyles.body,
            modifier = Modifier.align(Alignment.End).background(scheme.surfaceVariant, OpenCodeShape.card)
                .padding(horizontal = 12.dp, vertical = 8.dp),
        )
        Text("В корне проекта выполните", style = OpenCodeTextStyles.body)
        Text(
            "./gradlew test", fontFamily = OpenCodeFonts.monospace,
            color = scheme.tertiary, style = OpenCodeTextStyles.subheadline,
        )
    }
}
