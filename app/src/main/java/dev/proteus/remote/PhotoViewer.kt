package dev.proteus.remote

import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** Read-only variant for an already supplied image. No URI or network access. */
@Composable
internal fun PhotoViewer(title: String, bytes: ByteArray, onDismiss: () -> Unit) {
    key(bytes) { PhotoWindow(title, bytes, null, onDismiss) }
}

@Composable
internal fun DraftPhotoViewer(client: ClientSession) {
    val active by client.photoEditor.collectAsState()
    val editor = active ?: return
    val bytes = client.photoBytes(editor.image.id) ?: return
    key(editor) {
        val edit = DraftEdit(editor, { client.remainingPhotoBytes(editor) }, { client.applyPhoto(editor, it) })
        PhotoWindow(editor.image.name, bytes, edit) { client.closePhoto(editor) }
    }
}

private class DraftEdit(val state: DraftPhotoEditor, val budget: () -> Int, val apply: (ByteArray) -> String?)
private enum class Confirmation { RESET, DISCARD }

@Composable
private fun PhotoWindow(title: String, bytes: ByteArray, edit: DraftEdit?, dismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var photo by remember { mutableStateOf<Bitmap?>(null) }
    var loadError by remember { mutableStateOf<String?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var confirm by remember { mutableStateOf<Confirmation?>(null) }
    var saving by remember { mutableStateOf(false) }
    var view by remember { mutableStateOf(edit?.state?.view ?: PhotoView()) }
    var artwork by remember { mutableStateOf(edit?.state?.artwork ?: PhotoMarkup()) }
    fun change(next: PhotoMarkup) {
        artwork = next
        edit?.state?.artwork = next
    }
    fun move(next: PhotoView) {
        view = next
        edit?.state?.view = next
    }
    fun leave() {
        when {
            saving -> return
            artwork.marks.isNotEmpty() -> confirm = Confirmation.DISCARD
            artwork.marking -> change(artwork.copy(marking = false))
            else -> dismiss()
        }
    }
    fun applyMarks() {
        val bitmap = photo ?: return
        if (edit == null || saving || artwork.marks.isEmpty()) return
        val marks = artwork.marks
        val available = edit.budget()
        saving = true
        scope.launch {
            try {
                val jpeg = withContext(Dispatchers.Default) { markedJpeg(bitmap, marks, available) }
                problem = edit.apply(jpeg)
                if (problem == null) dismiss()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: ImportError) {
                problem = error.reason
            } catch (_: Exception) {
                problem = "Не удалось сохранить копию. Исходное вложение осталось в черновике."
            } finally {
                saving = false
            }
        }
    }

    LaunchedEffect(bytes) {
        try {
            photo = withContext(Dispatchers.Default) { displayPhoto(bytes) }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            loadError = "Не удалось открыть изображение."
        }
    }

    Dialog(
        onDismissRequest = ::leave,
        properties = DialogProperties(
            usePlatformDefaultWidth = false, decorFitsSystemWindows = false, dismissOnClickOutside = false,
        ),
    ) {
        val white = Color.White
        val buttonColors = ButtonDefaults.textButtonColors(contentColor = white, disabledContentColor = white.copy(alpha = .4f))
        val iconColors = IconButtonDefaults.iconButtonColors(contentColor = white, disabledContentColor = white.copy(alpha = .4f))
        val changed = artwork.marks.isNotEmpty() && !saving
        Column(
            Modifier.fillMaxSize().background(Color(0xff101012)).safeDrawingPadding(),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(::leave, enabled = !saving, colors = iconColors) {
                    Icon(Icons.Rounded.Close, if (artwork.marking) "Выйти из разметки" else "Закрыть просмотр")
                }
                if (artwork.marking) {
                    TextButton(
                        { change(artwork.undo()) }, Modifier.weight(1f), enabled = changed, colors = buttonColors,
                        contentPadding = PaddingValues(horizontal = 4.dp),
                    ) {
                        Text("Отменить штрих", maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    IconButton({ confirm = Confirmation.RESET }, enabled = changed, colors = iconColors) {
                        Icon(Icons.Rounded.Refresh, "Сбросить все пометки")
                    }
                    FilledIconButton(
                        ::applyMarks, enabled = changed,
                        colors = IconButtonDefaults.filledIconButtonColors(
                            containerColor = white, contentColor = Color.Black,
                            disabledContainerColor = Color(0xff303035), disabledContentColor = Color.LightGray,
                        ),
                    ) {
                        if (saving) CircularProgressIndicator(Modifier.size(18.dp), color = white, strokeWidth = 2.dp)
                        else Icon(Icons.Rounded.Check, "Применить к копии в черновике")
                    }
                } else {
                    Text(
                        title, Modifier.weight(1f), style = MaterialTheme.typography.titleSmall,
                        maxLines = 1, overflow = TextOverflow.Ellipsis, color = white,
                    )
                    if (edit != null && photo != null) {
                        TextButton({ change(artwork.copy(marking = true)) }, colors = buttonColors) {
                            Icon(Icons.Rounded.Edit, null, Modifier.size(18.dp))
                            Spacer(Modifier.width(6.dp))
                            Text("Пометить", maxLines = 1)
                        }
                    }
                }
            }
            Box(Modifier.weight(1f).fillMaxWidth().clip(androidx.compose.ui.graphics.RectangleShape), contentAlignment = Alignment.Center) {
                val loaded = photo
                when {
                    loaded != null -> PhotoCanvas(
                        loaded, view, artwork, !saving,
                        onView = ::move, onMark = { change(artwork.append(it)) }, onLimit = { problem = MARK_LIMIT },
                        modifier = Modifier.fillMaxSize().semantics { contentDescription = title },
                    )
                    loadError != null -> Text(loadError.orEmpty(), color = white)
                    else -> CircularProgressIndicator(color = white, strokeWidth = 2.dp)
                }
            }
            if (artwork.marking) {
                PenStrip(artwork.pen, !saving) { change(artwork.copy(pen = it)) }
                Text(
                    "В черновик попадёт JPEG-копия до 1600 пикс.", Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
                    color = Color.LightGray, style = MaterialTheme.typography.labelSmall,
                    maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
            } else if (photo != null) {
                TextButton(
                    { move(if (view.zoom > 1f) PhotoView() else PhotoView(3f)) }, colors = buttonColors,
                ) {
                    Text(if (view.zoom > 1f) (view.zoom * 100).roundToInt().toString() + " %  ·  Вписать" else "Увеличить")
                }
            }
        }
    }
    confirm?.let { action ->
        val resetting = action == Confirmation.RESET
        AlertDialog(
            onDismissRequest = { confirm = null },
            title = { Text(if (resetting) "Сбросить все пометки?" else "Выйти без сохранения?") },
            text = { Text("Пометки исчезнут. Вложение в черновике останется прежним.") },
            confirmButton = {
                TextButton({
                    change(artwork.clear().copy(marking = resetting))
                    confirm = null
                }) { Text(if (resetting) "Сбросить" else "Выйти") }
            },
            dismissButton = { TextButton({ confirm = null }) { Text("Продолжить рисовать") } },
        )
    }
    problem?.let { message ->
        AlertDialog(
            onDismissRequest = { problem = null },
            text = { Text(message) },
            confirmButton = { TextButton({ problem = null }) { Text("Понятно") } },
        )
    }
}

@Composable
private fun PenStrip(current: PhotoInk, enabled: Boolean, select: (PhotoInk) -> Unit) {
    Row(Modifier.horizontalScroll(rememberScrollState())) {
        for (pen in PhotoInk.entries) {
            val selected = current == pen
            Box(
                Modifier.size(48.dp).clip(CircleShape)
                    .semantics { contentDescription = pen.title }
                    .selectable(selected, enabled = enabled, role = Role.RadioButton) { select(pen) },
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    Modifier.size(28.dp).clip(CircleShape).background(Color(pen.argb))
                        .border(1.dp, Color.Gray, CircleShape),
                    contentAlignment = Alignment.Center,
                ) {
                    if (selected) {
                        val tint = if (pen == PhotoInk.BLACK || pen == PhotoInk.BLUE) Color.White else Color.Black
                        Icon(Icons.Rounded.Check, null, Modifier.size(18.dp), tint)
                    }
                }
            }
        }
    }
}
