// Adapted from anomalyco/opencode-mobile, android/feature/settings/AppearanceSettingsView.kt (MIT).
package dev.proteus.remote

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.expandVertically
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CornerSize
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp

internal fun LazyListScope.appearanceSections(
    settings: MobileSettings,
    palettes: Map<Appearance, ColorScheme>,
    dark: Boolean,
    update: UpdateMobileSettings,
    themes: () -> Unit,
) {
    settingsSection("mode", "Режим", "В режиме «Авто» оформление меняется вместе с Android.") {
        AppearanceModes(settings.mode) { update { copy(mode = it) } }
    }
    settingsSection("theme") {
        SettingsRowFrame(Modifier.clickable(role = Role.Button, onClick = themes)) {
            SettingsRowText("Тема", mobileThemes[settings.theme])
            ThemeSwatchTile(settings.theme, palettes, dark)
        }
    }
    settingsSection("geometry", "Интерфейс") {
        SettingsMenuRow("Скругление углов", settings.corners, Corners.entries, { "${it.dp} dp" }) {
            update { copy(corners = it) }
        }
        SettingsDivider()
        SettingsMenuRow("Размер виджетов чата", settings.widgetSize, WidgetSize.entries, { "${it.percent} %" }) {
            update { copy(widgetSize = it) }
        }
    }
    settingsSection("text", "Читаемость") {
        SettingsMenuRow("Размер текста", settings.textScale, TextScale.entries, { "${it.percent} %" }) {
            update { copy(textScale = it) }
        }
        SettingsDivider()
        SettingsToggleRow("Повышенный контраст", settings.highContrast) { update { copy(highContrast = it) } }
    }
}

@Composable
internal fun ThemesSettingsView(
    settings: MobileSettings,
    palettes: Map<Appearance, ColorScheme>,
    dark: Boolean,
    update: UpdateMobileSettings,
    back: () -> Boolean,
) {
    var query by rememberSaveable { mutableStateOf("") }
    val focus = LocalFocusManager.current
    var editing by remember { mutableStateOf(false) }
    val options = remember(query) { themesMatching(query).entries.toList() }
    val compact = LocalConfiguration.current.screenHeightDp < 520 || LocalDensity.current.fontScale > 1.5f
    SettingsPageScaffold(
        title = "Темы", back = back,
        aboveList = {
            OutlinedTextField(
                value = query, onValueChange = { query = it }, singleLine = true,
                placeholder = { Text("Поиск темы") }, shape = ProteusShape.control,
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { focus.clearFocus() }),
                leadingIcon = { Icon(Icons.Rounded.Search, null) },
                trailingIcon = {
                    if (query.isNotEmpty()) {
                        IconButton(onClick = { query = "" }, shape = ProteusShape.control) {
                            Icon(Icons.Rounded.Close, "Очистить поиск")
                        }
                    }
                },
                modifier = Modifier.padding(horizontal = 14.dp, vertical = 6.dp).fillMaxWidth()
                    .onFocusChanged { editing = it.isFocused },
            )
        },
    ) {
        // Keep the search field anchored when the IME appears. Only the preview scrolls away.
        if (!compact) item(key = "preview") {
            AnimatedVisibility(
                visible = !editing && query.isBlank(),
                enter = expandVertically(tween(180)) + fadeIn(tween(180)),
                exit = shrinkVertically(tween(180)) + fadeOut(tween(180)),
            ) { TranscriptPreview() }
        }
        if (options.isEmpty()) {
            item { Text("Темы не найдены", Modifier.padding(24.dp), color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
        itemsIndexed(options, key = { _, item -> item.key }) { index, (id, title) ->
            val selected = settings.theme == id
            val card = ProteusShape.card
            val square = CornerSize(0.dp)
            val shape = card.copy(
                topStart = if (index == 0) card.topStart else square,
                topEnd = if (index == 0) card.topEnd else square,
                bottomStart = if (index == options.lastIndex) card.bottomStart else square,
                bottomEnd = if (index == options.lastIndex) card.bottomEnd else square,
            )
            Box(
                Modifier.padding(horizontal = 14.dp).fillMaxWidth().clip(shape)
                    .background(MaterialTheme.colorScheme.outlineVariant)
                    .padding(
                        start = 1.dp, end = 1.dp, top = if (index == 0) 1.dp else 0.dp,
                        bottom = if (index == options.lastIndex) 1.dp else 0.dp,
                    ).clip(shape).background(LocalSettingsColors.current.card),
            ) {
                Column {
                    SettingsRowFrame(
                        Modifier.selectable(selected, role = Role.RadioButton) {
                            focus.clearFocus()
                            update { copy(theme = id) }
                        },
                    ) {
                        ThemeSwatchTile(id, palettes, dark)
                        SettingsRowText(title)
                        if (selected) {
                            Icon(Icons.Rounded.Check, null, Modifier.size(20.dp), tint = LocalSettingsColors.current.selection)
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
                Modifier.offset(x = 8.5.dp * index).size(16.dp).background(knockout, ProteusShape.circle)
                    .padding(1.5.dp).background(color, ProteusShape.circle)
                    .border(0.5.dp, MaterialTheme.colorScheme.outline, ProteusShape.circle),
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
            modifier = Modifier.align(Alignment.End).background(scheme.surfaceVariant, ProteusShape.card)
                .padding(horizontal = 12.dp, vertical = 8.dp),
        )
        Text("В корне проекта выполните", style = OpenCodeTextStyles.body)
        Text(
            "./gradlew test", fontFamily = OpenCodeFonts.monospace,
            color = scheme.tertiary, style = OpenCodeTextStyles.subheadline,
        )
    }
}
