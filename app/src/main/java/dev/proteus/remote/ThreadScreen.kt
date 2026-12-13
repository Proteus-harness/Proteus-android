package dev.proteus.remote

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.input.key.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import java.time.ZoneId
import kotlinx.coroutines.launch

@Composable
fun ThreadScreen(ui: ClientState, client: ClientSession) {
    val pick = attachmentPicker(client)
    val thread = ui.thread
    if (thread == null) {
        Working("Открываем чат…")
        return
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        // The available height already excludes the header, system bars and IME.
        val layout = ThreadLayout(maxHeight.value.toInt())
        val running = thread.runId != null
        Column(Modifier.fillMaxSize()) {
            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                if (thread.messages.isEmpty() && !thread.truncated) {
                    if (!running && thread.requests.isEmpty()) {
                        EmptyState("Новая задача", "Напишите, что нужно сделать в этом проекте.")
                    }
                } else {
                    Transcript(thread)
                }
            }
            if (running && !layout.inlineStop) RunStatus(ui)
            if (thread.requests.isNotEmpty() && ui.online && ui.fresh) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    if (running) ComposerAction(ui, client, false) {}
                    Box(Modifier.weight(1f)) {
                        PendingActions(thread.requests, ui.actionable, layout, client::prompt)
                    }
                }
            } else {
                Composer(ui, client, layout, pick)
            }
        }
    }
}

@Composable
private fun BoxScope.Transcript(thread: ChatState) {
    val prefs = LocalAppSettings.current
    val follow = prefs.autoScroll
    val zone = ZoneId.systemDefault()
    val stamps = remember(thread.messages, prefs.showTimestamps, zone) {
        if (prefs.showTimestamps) threadTimestamps(thread.messages, zone) else emptyMap()
    }
    val rows = remember(thread.messages, prefs.tools, follow) {
        threadRows(thread.messages, prefs.tools, follow)
    }
    // A reversed list anchors the viewport at the live end without pulling
    // readers out of history. In manual mode the top visible message anchors
    // streaming updates instead. Open at the bottom only on first entry.
    val state = key(follow) { rememberLazyListState(if (follow) 0 else rows.lastIndex) }
    val scope = rememberCoroutineScope()
    val showJump by remember(state, follow) {
        derivedStateOf { if (follow) state.canScrollBackward else state.canScrollForward }
    }
    LazyColumn(
        Modifier.fillMaxSize(), state = state, reverseLayout = follow,
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(0.dp, Alignment.Top),
    ) {
        if (!follow && thread.truncated) item("truncated") { Truncated() }
        items(rows, key = { it.key }, contentType = { it.message?.role }) { row ->
            val message = row.message
            if (message == null) {
                Spacer(Modifier.height(2.dp))
                return@items
            }
            val user = message.role == "user"
            Column(Modifier.fillMaxWidth().padding(vertical = if (user) 12.dp else 8.dp)) {
                if (user) stamps[message]?.let { stamp ->
                    Text(
                        stamp, Modifier.align(Alignment.CenterHorizontally).padding(bottom = 16.dp),
                        style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                when {
                    row.steps.isNotEmpty() -> ToolActivity(row.steps, prefs.tools == ToolVisibility.EXPANDED)
                    user -> UserBubble(message)
                    message.role == "assistant" -> AssistantMarkdown(message.text, message.streaming)
                    else -> Detail(message)
                }
            }
        }
        if (follow && thread.truncated) item("truncated") { Truncated() }
    }
    if (showJump) {
        FilledIconButton(
            onClick = { scope.launch { state.animateScrollToItem(if (follow) 0 else rows.lastIndex) } },
            shape = CircleShape,
            colors = IconButtonDefaults.filledIconButtonColors(
                containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                contentColor = MaterialTheme.colorScheme.onSurface,
            ),
            modifier = Modifier.align(Alignment.BottomCenter).padding(8.dp).size(44.dp)
                .border(0.5.dp, MaterialTheme.colorScheme.outlineVariant, CircleShape),
        ) { Icon(Icons.Rounded.KeyboardArrowDown, "К последнему сообщению") }
    }
}

@Composable
private fun Truncated() {
    Text(
        "Часть переписки доступна только на компьютере", Modifier.fillMaxWidth(),
        textAlign = TextAlign.Center, color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodySmall,
    )
}

@Composable
private fun UserBubble(message: Message) {
    var long by remember(message.text) { mutableStateOf(false) }
    var expanded by rememberSaveable(message.id) { mutableStateOf(false) }
    BoxWithConstraints(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterEnd) {
        Surface(
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            contentColor = MaterialTheme.colorScheme.onSurface,
            shape = RoundedCornerShape(10.dp),
            modifier = Modifier.widthIn(max = maxWidth * 0.82f),
        ) {
            Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
                SelectionContainer {
                    Text(
                        message.text, style = MaterialTheme.typography.bodyLarge,
                        maxLines = if (expanded) Int.MAX_VALUE else if (long) 8 else 12,
                        overflow = TextOverflow.Ellipsis,
                        onTextLayout = { if (!long && it.hasVisualOverflow) long = true },
                    )
                }
                if (long) {
                    Row(
                        Modifier.clickable { expanded = !expanded }.heightIn(min = 32.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(if (expanded) "Свернуть" else "Показать ещё", style = MaterialTheme.typography.bodySmall)
                        Icon(if (expanded) Icons.Rounded.KeyboardArrowUp else Icons.Rounded.KeyboardArrowDown,
                            null, Modifier.size(16.dp))
                    }
                }
            }
        }
    }
}

@Composable
private fun Detail(message: Message) {
    var expanded by remember(message.id) { mutableStateOf(false) }
    val tool = message.role == "tool"
    val questionStatus = message.questionStatus()
    val detail = remember(message) { message.detailText() }
    val long = detail.length > 240 || detail.count { it == '\n' } > 3
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        when {
            questionStatus == QuestionStatus.ANSWERED -> {
                Icon(Icons.Rounded.Check, null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.tertiary)
                Spacer(Modifier.width(6.dp))
            }
            message.streaming -> {
                CircularProgressIndicator(
                    Modifier.size(14.dp), strokeWidth = 1.5.dp, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.width(6.dp))
            }
        }
        SelectionContainer(Modifier.weight(1f)) {
            Text(
                if (long && !expanded) detail.take(260) else detail,
                maxLines = if (long && !expanded) 3 else Int.MAX_VALUE, overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                fontFamily = if (tool && questionStatus == null) OpenCodeFonts.monospace else OpenCodeFonts.system,
            )
        }
        if (long) {
            IconButton(onClick = { expanded = !expanded }, modifier = Modifier.size(48.dp)) {
                Icon(
                    if (expanded) Icons.Rounded.KeyboardArrowUp else Icons.Rounded.KeyboardArrowDown,
                    if (expanded) "Свернуть" else "Развернуть", tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun RunStatus(ui: ClientState) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val muted = MaterialTheme.colorScheme.onSurfaceVariant
        if (ui.thread?.requests?.isNotEmpty() == true && ui.sending == null && ui.cancelledRun == null) {
            Icon(Icons.Rounded.Info, null, Modifier.size(16.dp), tint = muted)
        } else {
            CircularProgressIndicator(Modifier.size(14.dp), strokeWidth = 1.5.dp, color = muted)
        }
        Text(ui.runLabel(), style = MaterialTheme.typography.bodyMedium, maxLines = 1, color = muted)
    }
}

@Composable
private fun ComposerAction(ui: ClientState, client: ClientSession, canSend: Boolean, send: () -> Unit) {
    val stopping = ui.thread?.runId != null
    val enabled = if (stopping) ui.canCancel else canSend
    val colors = MaterialTheme.colorScheme
    val face by animateColorAsState(
        when {
            !enabled -> colors.surfaceContainerHigh
            stopping -> colors.onSurface
            else -> colors.primary
        }, label = "sendFace",
    )
    val ink = when {
        !enabled -> colors.onSurfaceVariant
        stopping -> colors.surface
        else -> colors.onPrimary
    }
    IconButton(
        onClick = if (stopping) client::cancel else send,
        enabled = enabled,
        modifier = Modifier.size(48.dp).semantics {
            contentDescription = if (stopping) "Остановить задачу" else "Отправить задачу"
            if (stopping) stateDescription = ui.runLabel()
        },
    ) {
        Box(Modifier.size(40.dp).background(face, CircleShape), contentAlignment = Alignment.Center) {
            when {
                ui.sending == Action.SEND || ui.sending == Action.CANCEL ->
                    CircularProgressIndicator(Modifier.size(17.dp), color = ink, strokeWidth = 2.dp)
                stopping -> Box(Modifier.size(14.dp).background(ink, RoundedCornerShape(3.dp)))
                else -> Canvas(Modifier.size(20.dp)) {
                    val tip = Offset(center.x, 2.dp.toPx())
                    val stroke = 2.dp.toPx()
                    drawLine(ink, tip, Offset(center.x, size.height - 2.dp.toPx()), stroke, StrokeCap.Round)
                    for (sign in listOf(-1, 1)) {
                        drawLine(ink, tip, tip + Offset(sign * 7.dp.toPx(), 7.dp.toPx()), stroke, StrokeCap.Round)
                    }
                }
            }
        }
    }
}

@Composable
private fun PendingActions(requests: List<Pending>, enabled: Boolean, layout: ThreadLayout, open: (Pending) -> Unit) {
    LazyColumn(
        Modifier.fillMaxWidth().heightIn(max = layout.pendingHeightDp.dp),
        contentPadding = if (layout.compact) PaddingValues(horizontal = 8.dp, vertical = 4.dp)
            else PaddingValues(horizontal = 14.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(requests, key = { it.id }) { pending ->
            Surface(
                shape = RoundedCornerShape(13.dp),
                color = MaterialTheme.colorScheme.surfaceContainer,
                contentColor = MaterialTheme.colorScheme.onSurface,
                border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            ) {
                Row(
                    Modifier.padding(horizontal = 12.dp, vertical = if (layout.compact) 4.dp else 10.dp).fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        remember(pending) { pending.preview() },
                        style = MaterialTheme.typography.titleSmall, modifier = Modifier.weight(1f),
                        maxLines = if (layout.compact) 2 else 3, overflow = TextOverflow.Ellipsis,
                    )
                    if (pending !is Pending.OnDesktop) {
                        Spacer(Modifier.width(8.dp))
                        Button(
                            onClick = { open(pending) }, enabled = enabled,
                            shape = RoundedCornerShape(9.dp), modifier = Modifier.heightIn(min = 48.dp),
                            colors = ButtonDefaults.buttonColors(
                                containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                                contentColor = MaterialTheme.colorScheme.onSurface,
                            ),
                            contentPadding = PaddingValues(horizontal = if (layout.compact) 12.dp else 18.dp, vertical = 8.dp),
                        ) {
                            Text(if (pending is Pending.Approval) "Проверить" else "Ответить", maxLines = 1)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Composer(
    ui: ClientState, client: ClientSession, layout: ThreadLayout, pick: (PickKind) -> Unit,
) {
    val focus = LocalFocusManager.current
    val bytes = remember(ui.draft) { ui.draft.encodeToByteArray().size }
    val tooLong = bytes > MAX_TEXT
    var panel by remember(ui.selected) { mutableStateOf<ComposerPanel?>(null) }
    fun open(next: ComposerPanel) {
        focus.clearFocus()
        if (next == ComposerPanel.OPTIONS && ui.optionsStatus != OptionsStatus.ERROR) client.refreshOptions()
        panel = next
    }
    val settings = LocalAppSettings.current
    val canSend = ui.canSend && !tooLong && (ui.draft.isNotBlank() || ui.attachments.isNotEmpty())
    fun submit() {
        if (!canSend) return
        focus.clearFocus()
        if (ui.unconfirmed) open(ComposerPanel.CONFIRM) else client.send()
    }
    var focused by remember(ui.selected) { mutableStateOf(false) }
    val expanded = !layout.inlineStop && (
        ui.thread?.messages?.isEmpty() == true || focused || ui.draft.isNotEmpty() ||
            ui.attachments.isNotEmpty() || panel != null
        )
    val keyboard = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    val margin by animateDpAsState(if (keyboard || layout.compact) 8.dp else 20.dp, label = "composerInset")
    Surface(
        shape = RoundedCornerShape(12.dp), color = MaterialTheme.colorScheme.surfaceContainer,
        contentColor = MaterialTheme.colorScheme.onSurface,
        border = BorderStroke(0.5.dp, MaterialTheme.colorScheme.outlineVariant),
        modifier = Modifier.padding(horizontal = margin, vertical = layout.composerPaddingDp.dp).fillMaxWidth(),
    ) {
        Column(Modifier.padding(horizontal = 6.dp, vertical = 4.dp)) {
            if (layout.heightDp >= 260 && ui.attachments.isNotEmpty()) AttachmentStrip(ui, client)
            ComposerLayout(
                expanded = expanded,
                input = {
                    ComposerInput(
                        ui.draft, client::edit, layout.composerLines,
                        KeyboardOptions(
                            capitalization = KeyboardCapitalization.Sentences,
                            imeAction = if (settings.returnKeySends) ImeAction.Send else ImeAction.Default,
                        ),
                        Modifier.fillMaxWidth().onFocusChanged { focused = it.isFocused }
                            .onPreviewKeyEvent { event ->
                                if (!settings.returnKeySends || event.key != Key.Enter || event.isShiftPressed) {
                                    false
                                } else {
                                    if (event.type == KeyEventType.KeyDown && event.nativeKeyEvent.repeatCount == 0) submit()
                                    true
                                }
                            },
                        send = ::submit,
                    )
                },
                leading = {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        AddButton(ui, client::cancelImport) { open(ComposerPanel.ATTACHMENTS) }
                        if (expanded) ChatOptionsButton(ui) { open(ComposerPanel.OPTIONS) }
                    }
                },
                trailing = { ComposerAction(ui, client, canSend, ::submit) },
            )
        }
    }

    panel?.let { visible -> ComposerDialog(visible, ui, client, pick) { panel = null } }
    if (bytes > MAX_TEXT * 9 / 10) {
        Text(
            "$bytes / $MAX_TEXT байт", Modifier.fillMaxWidth().padding(end = 18.dp, bottom = 8.dp),
            style = MaterialTheme.typography.bodySmall, textAlign = TextAlign.End,
            color = if (tooLong) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
