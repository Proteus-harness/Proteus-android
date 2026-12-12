package dev.proteus.remote

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.Locale

internal enum class ComposerPanel(val setting: String? = null) {
    ATTACHMENTS, MODEL("model"), EFFORT("reasoning_effort"), CONFIRM
}

@Composable
internal fun AddButton(ui: ClientState, cancel: () -> Unit, open: () -> Unit) {
    Box(Modifier.padding(start = 3.dp, bottom = 4.dp)) {
        IconButton(onClick = if (ui.importing) cancel else open, enabled = ui.importing || ui.canPick) {
            if (ui.importing) {
                CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                Icon(Icons.Rounded.Close, "Отменить добавление вложений", Modifier.size(16.dp))
            } else Icon(
                Icons.Rounded.Add,
                if (ui.attachments.isEmpty()) "Прикрепить фото или файл" else "Вложения, " + ui.attachments.size,
                Modifier.size(23.dp),
            )
        }
        if (ui.attachments.isNotEmpty()) {
            Badge(
                Modifier.align(Alignment.TopEnd).padding(end = 1.dp, top = 1.dp),
                containerColor = MaterialTheme.colorScheme.secondary,
                contentColor = MaterialTheme.colorScheme.onSecondary,
            ) { Text(ui.attachments.size.toString()) }
        }
    }
}

@Composable
internal fun AttachmentStrip(ui: ClientState, client: ClientSession) {
    LazyRow(
        Modifier.fillMaxWidth().padding(top = 8.dp), contentPadding = PaddingValues(horizontal = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        items(ui.attachments, key = { it.id }) { file ->
            AttachmentChip(file, ui.canPick, client, Modifier.width(208.dp))
        }
    }
}

@Composable
private fun AttachmentChip(file: Attachment, removable: Boolean, client: ClientSession, modifier: Modifier) {
    val preview by produceState<ImageBitmap?>(null, file.id) {
        if (file.image) {
            val bytes = client.photoBytes(file.id) ?: return@produceState
            value = withContext(Dispatchers.IO) { thumbnail(bytes) }
        }
    }
    val label = remember(file) {
        val size = if (file.size >= 1024 * 1024) {
            String.format(Locale.forLanguageTag("ru"), "%.1f МиБ", file.size / 1048576f)
        } else if (file.size >= 1024) {
            ((file.size + 1023) / 1024).toString() + " КиБ"
        } else file.size.toString() + " Б"
        (if (file.image) "Фото" else "Файл") + " · " + size
    }
    Surface(
        modifier = modifier, shape = MaterialTheme.shapes.small,
        color = MaterialTheme.colorScheme.surfaceContainerHigh, contentColor = MaterialTheme.colorScheme.onSurface,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            val previewAction = if (file.image) {
                Modifier.clickable(enabled = removable, role = Role.Button, onClickLabel = "Посмотреть и пометить фото") {
                    client.previewPhoto(file.id)
                }
            } else Modifier
            Row(
                Modifier.weight(1f).then(previewAction).heightIn(min = 50.dp).padding(start = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                preview?.let {
                    Image(
                        bitmap = it, contentDescription = null, contentScale = ContentScale.Crop,
                        modifier = Modifier.padding(end = 8.dp).size(38.dp).clip(MaterialTheme.shapes.small),
                    )
                }
                Column(Modifier.weight(1f)) {
                    Text(file.name, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            IconButton({ client.removeFile(file.id) }, enabled = removable) {
                Icon(Icons.Rounded.Close, "Убрать " + file.name, Modifier.size(18.dp))
            }
        }
    }
}

@Composable
internal fun ChatOptionsBar(ui: ClientState, client: ClientSession, open: (ComposerPanel) -> Unit) {
    if (ui.optionsStatus == OptionsStatus.UNSUPPORTED) return
    if (ui.optionsStatus == OptionsStatus.ERROR) {
        TextButton(
            onClick = client::refreshOptions, enabled = ui.actionable,
            colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onSurfaceVariant),
        ) { Text("Обновить список моделей", style = MaterialTheme.typography.labelMedium) }
        return
    }
    if (ui.options.isEmpty()) return
    val waiting = ui.optionsStatus == OptionsStatus.LOADING || ui.sending == Action.SET_OPTION
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        for (field in ui.options) {
            val panel = ComposerPanel.entries.firstOrNull { it.setting == field.id } ?: continue
            val current = field.selectedName
            TextButton(
                { open(panel) },
                Modifier.weight(if (panel == ComposerPanel.MODEL) 1.4f else 1f)
                    .semantics { contentDescription = field.name + ", " + current },
                enabled = ui.idle && !waiting && field.options.isNotEmpty(),
                shape = MaterialTheme.shapes.small,
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 2.dp),
                colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onSurface),
            ) {
                Text(
                    current, Modifier.weight(1f, fill = false),
                    style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
                if (field.options.isNotEmpty()) Icon(Icons.Rounded.KeyboardArrowDown, null, Modifier.size(17.dp))
            }
        }
        if (waiting) CircularProgressIndicator(Modifier.padding(end = 6.dp).size(16.dp), strokeWidth = 2.dp)
    }
}

@Composable
internal fun ComposerDialog(
    panel: ComposerPanel, ui: ClientState, client: ClientSession,
    pick: (PickKind) -> Unit, open: (ComposerPanel) -> Unit, dismiss: () -> Unit,
) {
    if (panel == ComposerPanel.CONFIRM) {
        AlertDialog(
            onDismissRequest = dismiss, containerColor = MaterialTheme.colorScheme.surfaceContainer,
            title = { Text("Отправить повторно?") },
            text = { Text("Ответ от компьютера не пришёл. Предыдущая задача могла запуститься. Проверьте чат, чтобы не отправить её дважды.") },
            confirmButton = {
                TextButton({ dismiss(); client.send(confirmed = true) }, enabled = ui.canSend && ui.unconfirmed) {
                    Text("Отправить ещё раз")
                }
            },
            dismissButton = { TextButton(dismiss) { Text("Проверить чат") } },
        )
        return
    }
    val setting = ui.options.firstOrNull { it.id == panel.setting }
    Dialog(onDismissRequest = dismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(
            modifier = Modifier.windowInsetsPadding(WindowInsets.safeDrawing).padding(12.dp)
                .widthIn(max = 520.dp).fillMaxWidth(),
            shape = MaterialTheme.shapes.large,
            color = MaterialTheme.colorScheme.surfaceContainerLowest,
            contentColor = MaterialTheme.colorScheme.onSurface,
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        ) {
            Column(Modifier.padding(horizontal = 14.dp, vertical = 8.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        if (panel == ComposerPanel.ATTACHMENTS) "Вложения" else setting?.name ?: "Настройки чата",
                        Modifier.weight(1f), style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                    IconButton(dismiss) { Icon(Icons.Rounded.Close, "Закрыть") }
                }
                if (panel == ComposerPanel.ATTACHMENTS) {
                    Column(
                        Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        ui.attachments.forEach { file ->
                            key(file.id) { AttachmentChip(file, ui.canPick, client, Modifier.fillMaxWidth()) }
                        }
                        if (ui.attachments.size < MAX_FILES) {
                            fun choose(kind: PickKind) { dismiss(); pick(kind) }
                            AddChoice("Фотографии", "До 5 МиБ на все фото. Модель получит изображения.") { choose(PickKind.PHOTO) }
                            AddChoice("Уменьшить фото", "Создать JPEG-копии до 1600 пикселей. Оригиналы останутся на телефоне.") {
                                choose(PickKind.REDUCED)
                            }
                            AddChoice(
                                "Файлы",
                                "До 5 МиБ каждый. В проекте на ПК файлы попадут в .proteus-attachments/. Модель сможет читать их инструментами. Короткий текст добавится в запрос.",
                            ) { choose(PickKind.FILE) }
                        } else Text(TOO_MANY, style = MaterialTheme.typography.bodySmall)
                        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                        ChatOptionsBar(ui, client, open)
                    }
                } else {
                    OptionList(ui, setting, client, dismiss)
                }
            }
        }
    }
}

@Composable
private fun AddChoice(title: String, description: String, select: () -> Unit) {
    Column(
        Modifier.fillMaxWidth().clip(MaterialTheme.shapes.medium)
            .background(MaterialTheme.colorScheme.surfaceContainer).clickable(role = Role.Button, onClick = select)
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        Text(title, style = MaterialTheme.typography.titleSmall)
        Text(description, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun ColumnScope.OptionList(
    ui: ClientState, setting: SessionSetting?, client: ClientSession, dismiss: () -> Unit,
) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Text("Только для этого чата", style = MaterialTheme.typography.bodySmall, color = muted)
    Spacer(Modifier.height(8.dp))
    when {
        ui.optionsStatus == OptionsStatus.LOADING -> {
            LinearProgressIndicator(Modifier.fillMaxWidth())
            Text("Проверяем доступные варианты…", Modifier.padding(vertical = 12.dp), color = muted)
        }
        ui.optionsStatus == OptionsStatus.ERROR -> {
            Text("Не удалось обновить варианты для этого чата.")
            TextButton(onClick = client::refreshOptions, enabled = ui.actionable) { Text("Повторить") }
        }
        setting == null || ui.optionsStatus != OptionsStatus.READY || setting.options.isEmpty() ->
            Text("Для этого чата выбор сейчас недоступен.", color = muted)
        else -> {
            var query by remember(setting.id) { mutableStateOf("") }
            if (setting.options.size > 8) {
                OutlinedTextField(
                    query, { query = it }, Modifier.fillMaxWidth(), singleLine = true,
                    placeholder = { Text("Поиск") }, shape = MaterialTheme.shapes.medium,
                )
            }
            val options = remember(setting, query) {
                if (query.isBlank()) setting.options else setting.options.filter {
                    it.name.contains(query.trim(), ignoreCase = true) ||
                        it.description?.contains(query.trim(), ignoreCase = true) == true
                }
            }
            if (options.isEmpty()) Text("Ничего не найдено", Modifier.padding(vertical = 12.dp), color = muted)
            key(query) {
                val state = rememberLazyListState(options.indexOfFirst { it.value == setting.value }.coerceAtLeast(0))
                LazyColumn(Modifier.fillMaxWidth().weight(1f, fill = false), state = state) {
                    items(options, key = { it.value }) { option ->
                        val selected = option.value == setting.value
                        Row(
                            Modifier.fillMaxWidth().selectable(selected, enabled = ui.idle, role = Role.RadioButton) {
                                if (!selected) client.setOption(setting.id, option.value)
                                dismiss()
                            }.padding(vertical = 8.dp).heightIn(min = 40.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(selected, onClick = null, enabled = ui.idle)
                            Spacer(Modifier.width(12.dp))
                            Column(Modifier.weight(1f)) {
                                Text(option.name, style = MaterialTheme.typography.bodyLarge)
                                option.description?.takeIf { it.isNotBlank() }?.let {
                                    Text(it, style = MaterialTheme.typography.bodySmall, color = muted)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
