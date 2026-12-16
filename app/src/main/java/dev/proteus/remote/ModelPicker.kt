package dev.proteus.remote

import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CornerSize
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.KeyboardArrowDown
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
    val available = ui.optionsStatus != OptionsStatus.UNSUPPORTED && (fields.isNotEmpty() || busy || error)
    val prefs = LocalAppSettings.current
    val scale = prefs.widgetScale
    val rate = if (prefs.showTps) ui.thread?.messages?.lastOrNull { it.turn != null }?.turn?.tps else null
    if (!available && rate == null) return
    val colors = MaterialTheme.colorScheme
    val focus = LocalFocusManager.current
    val open = visible?.settingId != null
    val queued = ui.deferred
    val caption = fields.mapNotNull { field ->
        val pending = queued?.takeIf { it.setting == field.id }
        val value = pending?.value ?: field.value
        when {
            field.id == ComposerChoices.MODEL -> ComposerChoices.current(field.copy(value = value))
            queued?.setting == ComposerChoices.MODEL -> null
            else -> field.effortSteps().firstOrNull { it.value == value }?.name
        }
    }.joinToString(" · ").ifBlank { "Модель" }
    val gap = with(LocalDensity.current) { 4.dp.roundToPx() }
    val position = remember(gap) { AboveBadge(gap) }
    val type = MaterialTheme.typography.bodyMedium
    val style = type.copy(fontSize = type.fontSize * scale, lineHeight = type.lineHeight * scale)
    val shape = ProteusShape.card.copy(bottomStart = CornerSize(0.dp), bottomEnd = CornerSize(0.dp))
    Row(
        Modifier.padding(horizontal = 24.dp).fillMaxWidth().clip(shape).background(colors.surfaceContainer),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.weight(1f)) {
            if (available) Row(
                Modifier.fillMaxWidth().heightIn(min = maxOf(48.dp, 44.dp * scale))
                    .then(if (open) Modifier.background(colors.surfaceContainerHighest) else Modifier)
                    .clickable(role = Role.Button, onClickLabel = "Модель и рассуждения") {
                        focus.clearFocus()
                        if (!error) client.ensureOptions()
                        show(if (fields.firstOrNull()?.id == ComposerChoices.EFFORT) ComposerPanel.EFFORT else ComposerPanel.MODEL)
                    }.padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    if (queued == null) caption else "→ $caption", Modifier.weight(1f, fill = false),
                    color = if (queued != null) colors.secondary else colors.onSurface,
                    style = style, maxLines = 1, overflow = TextOverflow.MiddleEllipsis,
                )
                val icon = Modifier.size(16.dp * scale)
                when {
                    busy -> CircularProgressIndicator(icon, strokeWidth = 1.5.dp)
                    error -> Icon(Icons.Rounded.Warning, "Ошибка загрузки моделей", icon, colors.error)
                    else -> Icon(Icons.Rounded.KeyboardArrowDown, null, icon, colors.onSurfaceVariant)
                }
            }
            if (visible != null && open) {
                Popup(position, onDismissRequest = { show(null) }, properties = PopupProperties(focusable = true)) {
                    Surface(
                        modifier = Modifier.width(306.dp * scale).heightIn(max = (layout.heightDp - 138).coerceIn(180, 460).dp),
                        shape = ProteusShape.card,
                        color = colors.surfaceContainer, contentColor = colors.onSurface,
                        border = BorderStroke(0.75.dp, colors.outlineVariant),
                    ) {
                        Column(Modifier.animateContentSize(tween(230), alignment = Alignment.BottomStart).padding(horizontal = 10.dp, vertical = 5.dp)) {
                            ModelPages(visible, ui, client) { show(null) }
                        }
                    }
                }
            }
        }
        if (rate != null) {
            var expanded by remember { mutableStateOf(false) }
            Box {
                Box(
                    Modifier.heightIn(min = 48.dp).clickable(role = Role.Button) { expanded = true }
                        .padding(horizontal = 12.dp), contentAlignment = Alignment.Center,
                ) {
                    Text(String.format(java.util.Locale.ROOT, "%.0f TPS", rate), style = style, maxLines = 1)
                }
                DropdownMenu(expanded, onDismissRequest = { expanded = false }) {
                    Text(
                        "Скорость последнего ответа\n" + String.format(java.util.Locale.forLanguageTag("ru"), "%.1f токенов/с", rate),
                        Modifier.padding(horizontal = 16.dp, vertical = 6.dp), style = MaterialTheme.typography.bodyMedium,
                    )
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
    val enabled = ui.canChoose
    val status = when {
        !ui.online || !ui.fresh -> "Ожидаем подключения…"
        ui.sending == Action.SET_OPTION -> "Применяем выбор…"
        ui.sending != null -> "Ожидаем подтверждения…"
        ui.thread?.runId != null -> "Выбор применится после ответа"
        else -> null
    }
    if (status != null) Text(status, Modifier.padding(6.dp), style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant)
    fun select(field: SessionSetting, choice: SessionOption) {
        if (!enabled) return
        client.chooseOption(ui.draftVisit, field.id, choice.value)
        dismiss()
    }
    when {
        ui.optionsStatus == OptionsStatus.ERROR -> Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Список недоступен", Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            TextButton(client::refreshOptions, enabled = ui.actionable) { Text("Повторить") }
        }
        ui.optionsStatus == OptionsStatus.LOADING && active == null ->
            Text("Загружаем модели…", Modifier.padding(8.dp), style = MaterialTheme.typography.bodySmall)
        active == null -> Text("Нет вариантов", Modifier.padding(8.dp), style = MaterialTheme.typography.bodySmall)
        effort != null && !modelsOpen -> {
            if (panel == ComposerPanel.MODEL) Row(
                Modifier.fillMaxWidth().clip(ProteusShape.control).clickable(
                    role = Role.Button, onClickLabel = "Выбрать модель",
                ) { modelsOpen = true }.heightIn(min = 48.dp).padding(horizontal = 4.dp),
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
                    .background(colors.surfaceContainerHighest, ProteusShape.control).padding(horizontal = 7.dp),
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
                    Modifier.fillMaxWidth().padding(vertical = 1.dp).clip(ProteusShape.control)
                        .then(if (selectedNow) Modifier.background(colors.surfaceContainerHigh) else Modifier)
                        .combinedClickable(
                            enabled = enabled, role = Role.RadioButton, onClick = { select(option) },
                            onLongClickLabel = "Показать подробности",
                            onLongClick = { detail = if (expanded) null else option.value },
                        ).semantics { selected = selectedNow }
                        .heightIn(min = 48.dp).padding(horizontal = 6.dp, vertical = 4.dp),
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
