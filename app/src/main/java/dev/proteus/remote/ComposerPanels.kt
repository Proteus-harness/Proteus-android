package dev.proteus.remote

import androidx.compose.animation.core.animate
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import java.util.Locale
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal enum class ComposerPanel(val settingId: String? = null) {
    ATTACHMENTS, MODEL(ComposerChoices.MODEL), EFFORT(ComposerChoices.EFFORT), CONFIRM;

    // A refresh may remove an option. Never substitute another field under a tap.
    fun setting(options: List<SessionSetting>) = options.firstOrNull { it.id == settingId && it.options.isNotEmpty() }
}

// Only display names are localized. Option values belong to the desktop and
// must round-trip exactly, including opaque IDs and the empty default value.
internal object ComposerChoices {
    const val MODEL = "model"
    const val EFFORT = "reasoning_effort"
    const val SEARCH_THRESHOLD = 8

    fun fields(settings: List<SessionSetting>) = listOfNotNull(
        settings.firstOrNull { it.id == MODEL && it.options.isNotEmpty() },
        settings.firstOrNull { it.id == EFFORT && it.options.isNotEmpty() },
    )

    fun title(id: String) = if (id == EFFORT) "Рассуждения" else "Модель чата"

    fun label(id: String, option: SessionOption): String {
        val name = option.name.trim()
        val key = name.lowercase(Locale.ROOT)
        if (key == "default" || key == "provider default" || key == "по умолчанию") return "По умолчанию"
        if (id != EFFORT) return name.ifBlank { "Модель" }
        return when (key) {
            "auto", "automatic" -> "Авто"
            "none", "off" -> "Без рассуждений"
            "minimal" -> "Минимальный"
            "low" -> "Низкий"
            "medium" -> "Средний"
            "high" -> "Высокий"
            "xhigh", "extra high", "extra-high", "very high" -> "Очень высокий"
            "max", "maximum" -> "Максимальный"
            "ultra" -> "Ультра"
            "persistent" -> "Постоянный"
            else -> name.ifBlank { "По умолчанию" }
        }
    }

    fun current(field: SessionSetting): String = field.options.firstOrNull { it.value == field.value }
        ?.let { label(field.id, it) } ?: title(field.id)

    fun detail(id: String, option: SessionOption): String? =
        if (id == EFFORT || label(id, option) == "По умолчанию") null
        else option.description?.trim()?.takeUnless {
            it.isBlank() || it.startsWith("Let the provider choose", ignoreCase = true)
        }

    fun search(field: SessionSetting, query: String): List<SessionOption> {
        val text = query.trim()
        if (text.isEmpty()) return field.options
        return field.options.filter {
            label(field.id, it).contains(text, ignoreCase = true) || it.name.contains(text, ignoreCase = true) ||
                it.group?.contains(text, ignoreCase = true) == true ||
                detail(field.id, it)?.contains(text, ignoreCase = true) == true
        }
    }
}

@Composable
internal fun ComposerInput(
    value: String, change: (String) -> Unit, lines: Int, keyboard: KeyboardOptions, modifier: Modifier,
    queued: Boolean,
    send: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    BasicTextField(
        value, change, modifier, maxLines = lines,
        keyboardActions = KeyboardActions(onSend = { send() }),
        keyboardOptions = keyboard,
        textStyle = MaterialTheme.typography.bodyLarge.copy(color = colors.onSurface),
        cursorBrush = SolidColor(colors.primary),
        decorationBox = { input ->
            Box(
                Modifier.fillMaxWidth().heightIn(min = 24.dp),
                contentAlignment = Alignment.CenterStart,
            ) {
                if (value.isEmpty()) Text(
                    if (queued) "Добавить в очередь…" else "Сообщение для Proteus", style = MaterialTheme.typography.bodyLarge, color = colors.onSurfaceVariant,
                    maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
                input()
            }
        },
    )
}

@Composable
internal fun AddButton(ui: ClientState, cancel: () -> Unit, open: () -> Unit) {
    Box(Modifier.size(48.dp), contentAlignment = Alignment.Center) {
        IconButton(onClick = if (ui.importing) cancel else open, enabled = ui.importing || ui.canPick) {
            if (ui.importing) {
                CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                Icon(Icons.Rounded.Close, "Отменить добавление вложений", Modifier.size(16.dp))
            } else Icon(
                Icons.Rounded.Add,
                if (ui.attachments.isEmpty()) "Прикрепить фото или файл" else "Вложения, " + ui.attachments.size,
                Modifier.size(23.dp * LocalAppSettings.current.widgetScale),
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
        Modifier.fillMaxWidth().padding(top = 5.dp), contentPadding = PaddingValues(horizontal = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        items(ui.attachments, key = { it.id }) { file ->
            AttachmentChip(file, ui.canPick, client, Modifier.width(if (file.image) 172.dp else 152.dp))
        }
    }
}

@Composable
private fun AttachmentChip(file: Attachment, removable: Boolean, client: ClientSession, modifier: Modifier) {
    val focus = LocalFocusManager.current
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
                    focus.clearFocus()
                    client.previewPhoto(file.id)
                }
            } else Modifier
            Row(
                Modifier.weight(1f).then(previewAction).heightIn(min = 48.dp).padding(start = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                preview?.let {
                    Image(
                        bitmap = it, contentDescription = null, contentScale = ContentScale.Crop,
                        modifier = Modifier.padding(end = 8.dp).size(34.dp).clip(MaterialTheme.shapes.small),
                    )
                }
                Column(Modifier.weight(1f)) {
                    Text(file.name, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                    Text(
                        label, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            IconButton({ client.removeFile(file.id) }, enabled = removable) {
                Icon(Icons.Rounded.Close, "Убрать " + file.name, Modifier.size(18.dp))
            }
        }
    }
}

@Composable
internal fun ComposerDialog(
    panel: ComposerPanel, ui: ClientState, client: ClientSession, pick: (PickKind) -> Unit, dismiss: () -> Unit,
) {
    if (panel == ComposerPanel.CONFIRM) {
        AlertDialog(
            shape = ProteusShape.card,
            onDismissRequest = dismiss, containerColor = MaterialTheme.colorScheme.surfaceContainer,
            title = { Text("Отправить повторно?") },
            text = { Text("Ответ от компьютера не пришёл. Предыдущая задача могла запуститься. Проверьте чат, чтобы не отправить её дважды.") },
            confirmButton = {
                TextButton(
                    shape = ProteusShape.control,
                    onClick = { dismiss(); client.send(ui.draftVisit, confirmed = true) },
                    enabled = ui.canSend && ui.unconfirmed,
                ) {
                    Text("Отправить ещё раз")
                }
            },
            dismissButton = { TextButton(dismiss, shape = ProteusShape.control) { Text("Проверить чат") } },
        )
        return
    }
    Dialog(onDismissRequest = dismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        val density = LocalDensity.current
        var drag by remember { mutableFloatStateOf(0f) }
        val handle = rememberDraggableState { delta -> drag = (drag + delta).coerceAtLeast(0f) }
        Box(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing), contentAlignment = Alignment.BottomCenter) {
            Spacer(Modifier.matchParentSize().pointerInput(dismiss) { detectTapGestures { dismiss() } })
            Surface(
                modifier = Modifier.widthIn(max = 472.dp).padding(8.dp).fillMaxWidth()
                    .offset { IntOffset(0, drag.roundToInt()) },
                shape = ProteusShape.card,
                color = MaterialTheme.colorScheme.surface,
                contentColor = MaterialTheme.colorScheme.onSurface,
                border = BorderStroke(0.5.dp, MaterialTheme.colorScheme.outlineVariant),
            ) {
                Column(Modifier.heightIn(max = 460.dp).padding(horizontal = 8.dp, vertical = 6.dp)) {
                    Box(
                        Modifier.fillMaxWidth().height(18.dp).draggable(
                            state = handle, orientation = Orientation.Vertical,
                            onDragStopped = { velocity ->
                                // OpenCode OnePickerTunables: 88 dp pull or 680 dp/s flick.
                                if (drag > with(density) { 88.dp.toPx() } || velocity > 680f * density.density) {
                                    dismiss()
                                } else {
                                    animate(drag, 0f) { value, _ -> drag = value.coerceAtLeast(0f) }
                                }
                            },
                        ), contentAlignment = Alignment.Center,
                    ) {
                        Box(Modifier.size(36.dp, 4.dp)
                            .background(MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(2.dp)))
                    }
                    AttachmentMenu(ui, client, pick, dismiss)
                }
            }
        }
    }
}

@Composable
private fun ColumnScope.AttachmentMenu(
    ui: ClientState, client: ClientSession, pick: (PickKind) -> Unit, dismiss: () -> Unit,
) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            "Вложения", Modifier.padding(start = 10.dp), style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold, maxLines = 1,
        )
        Text(
            ui.attachments.size.toString() + " из " + MAX_FILES, Modifier.weight(1f).padding(start = 8.dp),
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        IconButton(dismiss, Modifier.size(40.dp)) { Icon(Icons.Rounded.Close, "Закрыть") }
    }
    Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).fillMaxWidth()) {
        ui.attachments.forEach { file ->
            key(file.id) { AttachmentChip(file, ui.canPick, client, Modifier.fillMaxWidth().padding(bottom = 4.dp)) }
        }
        if (ui.attachments.size < MAX_FILES) {
            fun choose(kind: PickKind) {
                dismiss()
                pick(kind)
            }
            AddChoice("Фотографии", "До 5 МиБ на все фото") { choose(PickKind.PHOTO) }
            AddChoice("Уменьшить фото", "JPEG до 1600 пикс.") { choose(PickKind.REDUCED) }
            AddChoice("Файлы", "До 5 МиБ каждый") { choose(PickKind.FILE) }
            HorizontalDivider(Modifier.padding(horizontal = 10.dp), color = MaterialTheme.colorScheme.outlineVariant)
            Text(
                "Модель видит фото и может читать файлы в .proteus-attachments/ проекта на ПК. Короткий текст добавится в запрос.",
                Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        } else Text(
            "Чтобы добавить ещё, уберите одно из вложений.", Modifier.padding(10.dp),
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun AddChoice(title: String, hint: String, select: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clip(MaterialTheme.shapes.small)
            .clickable(role = Role.Button, onClick = select).heightIn(min = 40.dp)
            .padding(horizontal = 10.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
        Spacer(Modifier.width(8.dp))
        Text(
            hint, Modifier.weight(1f, fill = false), style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.End,
        )
    }
}
