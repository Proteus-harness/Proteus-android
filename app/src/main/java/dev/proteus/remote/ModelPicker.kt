package dev.proteus.remote

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties

// Like the model extension's popup.rs, the badge owns both pages. Its route IDs,
// groups, names and ordering come from the Desktop that owns the chat.
private class AboveBadge(private val gap: Int) : PopupPositionProvider {
    override fun calculatePosition(
        anchorBounds: IntRect, windowSize: IntSize, layoutDirection: LayoutDirection, popupContentSize: IntSize,
    ): IntOffset {
        val center = anchorBounds.center.x - popupContentSize.width / 2
        val left = center.coerceIn(2 * gap, (windowSize.width - popupContentSize.width - 2 * gap).coerceAtLeast(2 * gap))
        return IntOffset(left, (anchorBounds.top - gap - popupContentSize.height).coerceAtLeast(gap))
    }
}

@Composable
internal fun ModelBadge(
    ui: ClientState, client: ClientSession, layout: ThreadLayout, visible: ComposerPanel?, show: (ComposerPanel?) -> Unit,
) {
    val fields = remember(ui.options) { ComposerChoices.fields(ui.options) }
    val busy = ui.optionsStatus == OptionsStatus.LOADING || ui.sending == Action.SET_OPTION
    val error = ui.optionsStatus == OptionsStatus.ERROR
    if (ui.optionsStatus == OptionsStatus.UNSUPPORTED || fields.isEmpty() && !busy && !error) return
    val colors = MaterialTheme.colorScheme
    val focus = LocalFocusManager.current
    val open = visible?.settingId != null
    val caption = fields.mapNotNull { field ->
        if (field.id == ComposerChoices.MODEL) ComposerChoices.current(field)
        else field.effortSteps().firstOrNull { it.value == field.value }?.name
    }.joinToString(" · ").ifBlank { "Модель" }
    val gap = with(LocalDensity.current) { 4.dp.roundToPx() }
    val position = remember(gap) { AboveBadge(gap) }
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 22.dp)
            .background(colors.surfaceContainer.copy(alpha = 0.55f).compositeOver(colors.surface),
                RoundedCornerShape(topStart = 12.dp, topEnd = 12.dp)).padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box {
            Row(
                Modifier.heightIn(min = 38.dp).clip(OpenCodeShape.control)
                    .clickable(enabled = ui.idle && !busy, role = Role.Button, onClickLabel = "Модель и рассуждения") {
                        focus.clearFocus()
                        if (!error) client.refreshOptions()
                        show(if (fields.firstOrNull()?.id == ComposerChoices.EFFORT) ComposerPanel.EFFORT else ComposerPanel.MODEL)
                    }.padding(horizontal = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(caption, Modifier.weight(1f, fill = false)
                    .then(if (open) Modifier.background(colors.surfaceContainer, OpenCodeShape.control) else Modifier),
                    style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                if (busy) CircularProgressIndicator(Modifier.size(12.dp), strokeWidth = 1.5.dp)
                if (error) Icon(Icons.Rounded.Warning, "Ошибка загрузки моделей", Modifier.size(15.dp), colors.error)
            }
            if (visible != null && open) {
                Popup(position, onDismissRequest = { show(null) }, properties = PopupProperties(focusable = true)) {
                    Surface(
                        modifier = Modifier.width(282.dp).heightIn(max = (layout.heightDp - 150).coerceIn(124, 420).dp),
                        shape = RoundedCornerShape(16.dp),
                        color = colors.surfaceContainer, contentColor = colors.onSurface,
                        border = BorderStroke(0.75.dp, colors.outlineVariant),
                    ) {
                        Column(Modifier.padding(horizontal = 10.dp, vertical = 5.dp)) {
                            ModelPages(visible, ui, client) { show(null) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ColumnScope.ModelPages(
    panel: ComposerPanel, ui: ClientState, client: ClientSession, dismiss: () -> Unit,
) {
    val active = panel.setting(ui.options)
    val effort = ComposerPanel.EFFORT.setting(ui.options)?.takeIf { it.effortSteps().size >= 2 }
    var modelsOpen by remember(ui.selected, panel, effort != null) { mutableStateOf(false) }
    val enabled = ui.idle && ui.optionsStatus == OptionsStatus.READY
    fun select(field: SessionSetting, choice: SessionOption) {
        if (!enabled) return
        if (choice.value != field.value) client.setOption(field.id, choice.value)
        dismiss()
    }
    when {
        ui.optionsStatus == OptionsStatus.ERROR -> Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Список недоступен", Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            TextButton(client::refreshOptions, enabled = ui.actionable) { Text("Повторить") }
        }
        active == null -> Text("Нет вариантов", Modifier.padding(8.dp), style = MaterialTheme.typography.bodySmall)
        effort != null && !modelsOpen -> {
            if (panel == ComposerPanel.MODEL) Row(
                Modifier.fillMaxWidth().clip(OpenCodeShape.control).clickable(
                    role = Role.Button, onClickLabel = "Выбрать модель",
                ) { modelsOpen = true }.heightIn(min = 36.dp).padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null, Modifier.size(16.dp))
                Text(ComposerChoices.current(active), style = MaterialTheme.typography.bodyMedium,
                    maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
            }
            key(effort) { EffortSteps(effort, enabled) { select(effort, it) } }
        }
        else -> ModelList(active, enabled, if (modelsOpen) ({ modelsOpen = false }) else null) { select(active, it) }
    }
    if (ui.optionsStatus == OptionsStatus.LOADING) LinearProgressIndicator(Modifier.fillMaxWidth())
}

@Composable
private fun ColumnScope.ModelList(
    field: SessionSetting, enabled: Boolean, back: (() -> Unit)?, select: (SessionOption) -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    var searching by remember { mutableStateOf(false) }
    var query by remember { mutableStateOf("") }
    var detail by remember(field) { mutableStateOf<String?>(null) }
    val options = remember(field, query) { ComposerChoices.search(field, query) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        if (back != null) IconButton(back, Modifier.size(34.dp)) {
            Icon(Icons.AutoMirrored.Rounded.KeyboardArrowLeft, "Назад", Modifier.size(17.dp))
        }
        if (searching) {
            val focus = remember { FocusRequester() }
            LaunchedEffect(Unit) { focus.requestFocus() }
            BasicTextField(
                query, { query = it }, Modifier.weight(1f).focusRequester(focus)
                    .background(colors.surfaceContainerHighest, OpenCodeShape.control).padding(horizontal = 7.dp),
                singleLine = true, textStyle = MaterialTheme.typography.bodyMedium.copy(color = colors.onSurface),
                cursorBrush = SolidColor(colors.primary),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { if (enabled) options.singleOrNull()?.let(select) }),
                decorationBox = { fieldInput ->
                    Box(Modifier.heightIn(min = 32.dp), contentAlignment = Alignment.CenterStart) {
                        if (query.isEmpty()) Text("Поиск моделей", color = colors.onSurfaceVariant,
                            style = MaterialTheme.typography.bodyMedium, maxLines = 1)
                        fieldInput()
                    }
                },
            )
            IconButton({ query = ""; searching = false }, Modifier.size(36.dp)) {
                Icon(Icons.Rounded.Close, "Закрыть поиск", Modifier.size(17.dp))
            }
        } else {
            Text(if (field.id == ComposerChoices.MODEL) "Модель" else "Рассуждения",
                Modifier.weight(1f).padding(start = if (back == null) 6.dp else 0.dp),
                style = MaterialTheme.typography.titleSmall)
            if (field.id == ComposerChoices.MODEL) IconButton({ searching = true }, Modifier.size(36.dp)) {
                Icon(Icons.Rounded.Search, "Поиск модели или провайдера", Modifier.size(17.dp))
            }
        }
    }
    if (options.isEmpty()) {
        Text("Ничего не найдено", Modifier.padding(8.dp), style = MaterialTheme.typography.bodySmall)
    } else key(query) {
        val initial = remember(options, field.value) { (options.indexOfFirst { it.value == field.value } - 2).coerceAtLeast(0) }
        LazyColumn(Modifier.fillMaxWidth().weight(1f, fill = false), state = rememberLazyListState(initial)) {
            itemsIndexed(options, key = { _, option -> option.value }) { index, option ->
                if (option.group != null && option.group != options.getOrNull(index - 1)?.group) {
                    if (index > 0) HorizontalDivider(thickness = 0.5.dp, color = colors.outlineVariant)
                    Text(option.group, Modifier.fillMaxWidth().padding(6.dp).semantics { heading() },
                        style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
                }
                val selectedNow = field.value == option.value
                val expanded = detail == option.value
                Column(
                    Modifier.fillMaxWidth().padding(vertical = 1.dp).clip(RoundedCornerShape(6.dp))
                        .then(if (selectedNow) Modifier.background(colors.surfaceContainerHigh) else Modifier)
                        .combinedClickable(
                            enabled = enabled, role = Role.RadioButton, onClick = { select(option) },
                            onLongClickLabel = "Показать подробности",
                            onLongClick = { detail = if (expanded) null else option.value },
                        ).semantics { selected = selectedNow }
                        .heightIn(min = 34.dp).padding(horizontal = 6.dp, vertical = 4.dp),
                    verticalArrangement = Arrangement.Center,
                ) {
                    Text(ComposerChoices.label(field.id, option), style = MaterialTheme.typography.bodyMedium,
                        maxLines = if (expanded) Int.MAX_VALUE else 1, overflow = TextOverflow.MiddleEllipsis)
                    if (expanded) ComposerChoices.detail(field.id, option)?.let {
                        Text(it, style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
                    }
                }
            }
        }
    }
}
