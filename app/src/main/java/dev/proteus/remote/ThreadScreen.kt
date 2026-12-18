package dev.proteus.remote

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Send
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.input.key.*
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
    val pick = attachmentPicker(client, ui.draftVisit)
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
                    Transcript(thread, ui, client)
                }
            }
            if (thread.requests.isNotEmpty() && ui.online && ui.fresh) {
                if (running && !layout.inlineStop) RunStatus(ui)
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    if (running) ComposerAction(ui, stopping = true, enabled = ui.canCancel, onClick = client::cancel)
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
private fun BoxScope.Transcript(thread: ChatState, ui: ClientState, client: ClientSession) {
    val live = ui.online && ui.fresh
    val prefix = ui.history
    val messages = remember(thread.messages, prefix) { prefix?.let { it.messages + thread.messages } ?: thread.messages }
    val earlier = ui.older != null
    val clipped = prefix?.clipped ?: (thread.truncated && thread.older == null)
    val prefs = LocalAppSettings.current
    val follow = prefs.autoScroll
    val zone = ZoneId.systemDefault()
    val stamps = remember(messages, prefs.showTimestamps, zone) {
        if (prefs.showTimestamps) threadTimestamps(messages, zone) else emptyMap()
    }
    val completeTail = live && thread.runId == null && thread.requests.isEmpty()
    val rows = remember(messages, prefs.tools, completeTail) {
        threadRows(messages, prefs.tools, completeTail)
    }
    val end = (rows.lastIndex + if (earlier || clipped) 1 else 0).coerceAtLeast(0)
    val state = rememberLazyListState(end)
    val scope = rememberCoroutineScope()
    val details = remember(thread.chat) { CallDetails() }
    // Anchor the first message, not the paging button. LazyColumn keeps
    // stable keys when the reader moves elsewhere while the RPC is pending.
    var priorStart by remember(thread.chat) { mutableStateOf(prefix?.older) }
    var priorSize by remember(thread.chat) { mutableIntStateOf(prefix?.messages?.size ?: 0) }
    LaunchedEffect(prefix) {
        val was = priorSize
        val prepended = was == 0 || priorStart != prefix?.older
        priorStart = prefix?.older
        priorSize = prefix?.messages?.size ?: 0
        if (prepended && prefix != null && prefix.messages.size > was &&
            state.firstVisibleItemIndex == 0 && !state.isScrollInProgress) {
            val added = prefix.messages.size - was
            val first = messages.getOrNull(added)?.id
            val anchor = rows.indexOfFirst { row -> row.message?.id == first || row.steps.any { it.id == first } }
            if (anchor > 0) state.scrollToItem((anchor - 1 + if (earlier || clipped) 1 else 0).coerceAtLeast(0))
        }
    }
    val showJump by remember(state) { derivedStateOf { state.canScrollForward } }
    // Lay out from the top. Disclosure and async preview sizes then move only
    // the rows below the tapped header. Follow actual message changes when
    // the reader was already at the end, never a local remeasurement.
    DisposableEffect(thread.messages, follow) {
        if (follow && !state.canScrollForward && !state.isScrollInProgress) {
            state.requestScrollToItem(end)
        }
        onDispose {}
    }
    LazyColumn(
        Modifier.fillMaxSize(), state = state,
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.Top,
    ) {
        if (earlier || clipped) item("truncated") {
            if (earlier) Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                TextButton(onClick = client::loadOlder, enabled = live && !ui.loadingHistory, shape = ProteusShape.control) {
                    Text(if (ui.loadingHistory) "Загружаем…" else "Показать предыдущие сообщения")
                }
            } else Truncated()
        }
        items(rows, key = { it.key }, contentType = { it.message?.role }) { row ->
            val message = row.message
            if (message == null) {
                Spacer(Modifier.height(2.dp))
                return@items
            }
            val user = message.role == "user"
            Column(Modifier.fillMaxWidth().padding(vertical = when {
                user -> 10.dp
                row.steps.isNotEmpty() -> 2.dp
                else -> 6.dp
            })) {
                if (user) stamps[message]?.let { stamp ->
                    Text(
                        stamp, Modifier.align(Alignment.CenterHorizontally).padding(bottom = 16.dp),
                        style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                when {
                    row.steps.isNotEmpty() -> ToolActivity(
                        row.steps, prefs.tools == ToolVisibility.EXPANDED, live, details,
                    ) { watch, rowId -> client.toolDetail(thread.chat, watch, rowId) }
                    user -> UserBubble(message)
                    message.role == "assistant" -> AssistantMarkdown(message.text, message.streaming)
                    else -> Detail(message)
                }
                row.footer?.let { TurnCaption(it, zone) }
            }
        }
    }
    if (showJump) {
        FilledIconButton(
            onClick = { scope.launch { state.animateScrollToItem(end) } },
            shape = ProteusShape.control,
            colors = IconButtonDefaults.filledIconButtonColors(
                containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                contentColor = MaterialTheme.colorScheme.onSurface,
            ),
            modifier = Modifier.align(Alignment.BottomCenter).padding(8.dp).size(44.dp)
                .border(0.5.dp, MaterialTheme.colorScheme.outlineVariant, ProteusShape.control),
        ) { Icon(Icons.Rounded.KeyboardArrowDown, "К последнему сообщению") }
    }
}

@Composable
private fun TurnCaption(footer: TurnFooter, zone: ZoneId) {
    val prefs = LocalAppSettings.current
    val caption = remember(footer, prefs, zone) { footer.caption(prefs, zone) }
    if (caption.isEmpty() && footer.answer.isEmpty()) return
    Row(Modifier.fillMaxWidth().heightIn(min = 30.dp), verticalAlignment = Alignment.CenterVertically) {
        if (footer.answer.isNotEmpty()) {
            val answer = remember(footer.answer) { footer.answer.joinToString("\n\n") }
            CopyText(answer, "Ответ", "Копировать ответ")
        }
        val type = MaterialTheme.typography.labelMedium
        Text(
            caption, Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = type.copy(fontSize = type.fontSize * prefs.widgetScale),
            maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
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
            shape = ProteusShape.card,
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
        Modifier.padding(horizontal = 6.dp, vertical = 4.dp),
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
private fun ComposerAction(ui: ClientState, stopping: Boolean, enabled: Boolean, onClick: () -> Unit) {
    val scale = LocalAppSettings.current.widgetScale
    val queue = !stopping && ui.thread?.runId != null
    val colors = MaterialTheme.colorScheme
    val face by animateColorAsState(
        when {
            !enabled -> colors.onSurface.copy(alpha = 0.1f)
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
        onClick = onClick,
        enabled = enabled,
        modifier = Modifier.size(48.dp).semantics {
            contentDescription = when {
                stopping -> "Остановить задачу"
                queue -> "Добавить в очередь"
                else -> "Отправить задачу"
            }
            if (stopping) stateDescription = ui.runLabel()
        },
    ) {
        Box(Modifier.size(26.dp * scale).background(face, ProteusShape.control), contentAlignment = Alignment.Center) {
            when {
                ui.sending == (if (stopping) Action.CANCEL else Action.SEND) ->
                    CircularProgressIndicator(Modifier.size(17.dp), color = ink, strokeWidth = 2.dp)
                stopping -> Box(Modifier.size(14.dp * scale).background(ink, RoundedCornerShape(3.dp)))
                queue -> Icon(Icons.AutoMirrored.Rounded.Send, null, Modifier.size(17.dp * scale), tint = ink)
                else -> Canvas(Modifier.size(15.dp)) {
                    val tip = Offset(center.x, 2.dp.toPx())
                    val stroke = 2.dp.toPx()
                    drawLine(ink, tip, Offset(center.x, size.height - 2.dp.toPx()), stroke, StrokeCap.Round)
                    for (sign in listOf(-1, 1)) {
                        drawLine(ink, tip, tip + Offset(sign * 5.dp.toPx(), 5.dp.toPx()), stroke, StrokeCap.Round)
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
                shape = ProteusShape.card,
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
                            shape = ProteusShape.control, modifier = Modifier.heightIn(min = 48.dp),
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
        panel = next
    }
    val settings = LocalAppSettings.current
    val running = ui.thread?.runId != null
    val canSend = ui.canSend && !tooLong && (ui.draft.isNotBlank() || ui.attachments.isNotEmpty())
    fun submit() {
        if (!canSend) return
        focus.clearFocus()
        if (ui.unconfirmed) open(ComposerPanel.CONFIRM) else client.send(ui.draftVisit)
    }
    ModelBadge(ui, client, layout, visible = panel) { panel = it }
    Surface(
        shape = ProteusShape.card, color = MaterialTheme.colorScheme.surfaceContainerHigh,
        contentColor = MaterialTheme.colorScheme.onSurface,
        modifier = Modifier.padding(horizontal = 12.dp).padding(bottom = layout.composerPaddingDp.dp).fillMaxWidth(),
    ) {
        Column(Modifier.padding(horizontal = 4.dp, vertical = 2.dp)) {
            if (layout.heightDp >= 260 && ui.attachments.isNotEmpty()) AttachmentStrip(ui, client)
            ComposerLayout(
                layout = layout,
                input = {
                    ComposerInput(
                        ui.draft, { client.edit(ui.draftVisit, it) }, layout.composerLines,
                        KeyboardOptions(
                            capitalization = KeyboardCapitalization.Sentences,
                            imeAction = if (settings.returnKeySends) ImeAction.Send else ImeAction.Default,
                        ),
                        Modifier.fillMaxWidth()
                            .onPreviewKeyEvent { event ->
                                if (!settings.returnKeySends || event.key != Key.Enter || event.isShiftPressed) {
                                    false
                                } else {
                                    if (event.type == KeyEventType.KeyDown && event.nativeKeyEvent.repeatCount == 0) submit()
                                    true
                                }
                            },
                        queued = running, send = ::submit,
                    )
                },
                leading = {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        AddButton(ui, { client.cancelImport(ui.draftVisit) }) { open(ComposerPanel.ATTACHMENTS) }
                        if (running && !layout.inlineStop) RunStatus(ui)
                    }
                },
                trailing = {
                    Row {
                        if (running) ComposerAction(ui, stopping = true, enabled = ui.canCancel, onClick = client::cancel)
                        ComposerAction(ui, stopping = false, enabled = canSend, onClick = ::submit)
                    }
                },
            )
        }
    }

    panel?.takeIf { it.settingId == null }?.let { visible ->
        ComposerDialog(visible, ui, client, pick) { panel = null }
    }
    if (bytes > MAX_TEXT * 9 / 10) {
        Text(
            "$bytes / $MAX_TEXT байт", Modifier.fillMaxWidth().padding(end = 18.dp, bottom = 8.dp),
            style = MaterialTheme.typography.bodySmall, textAlign = TextAlign.End,
            color = if (tooLong) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
