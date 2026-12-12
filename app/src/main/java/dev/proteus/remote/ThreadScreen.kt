package dev.proteus.remote

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.border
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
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
            if (running && !layout.inlineStop) RunStatus(ui, client)
            if (thread.requests.isNotEmpty() && ui.online && ui.fresh) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    if (running && layout.inlineStop) StopButton(ui, client)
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
    val rows = remember(thread.messages) { transcriptRows(thread.messages) }
    val state = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val showJump by remember(state) { derivedStateOf { state.firstVisibleItemIndex > 0 } }
    LazyColumn(
        Modifier.fillMaxSize(), state = state, reverseLayout = true,
        contentPadding = PaddingValues(start = 18.dp, end = 18.dp, top = 20.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp, Alignment.Top),
    ) {
        items(rows, key = { it.key }, contentType = { it.message?.role }) { row ->
            val message = row.message
            if (message == null) {
                // A real, measurable bottom anchor plus the inter-item gap
                // replaces the previous 20 dp of bottom content padding.
                Spacer(Modifier.height(2.dp))
                return@items
            }
            when (message.role) {
                "user" -> Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                    Surface(
                        color = MaterialTheme.colorScheme.surfaceContainerHighest,
                        contentColor = MaterialTheme.colorScheme.onSurface,
                        shape = RoundedCornerShape(13.dp),
                        modifier = Modifier.widthIn(max = 580.dp).padding(start = 30.dp),
                    ) {
                        SelectionContainer {
                            Text(
                                message.text, Modifier.padding(horizontal = 12.dp, vertical = 9.dp),
                                style = MaterialTheme.typography.bodyLarge,
                            )
                        }
                    }
                }
                "assistant" -> AssistantMarkdown(message.text, message.streaming)
                else -> Detail(message)
            }
        }
        if (thread.truncated) item("truncated") {
            Text(
                "Часть переписки доступна только на компьютере", Modifier.fillMaxWidth(),
                textAlign = TextAlign.Center, color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
    if (showJump) {
        FilledIconButton(
            onClick = { scope.launch { state.animateScrollToItem(0) } },
            shape = RoundedCornerShape(10.dp),
            colors = IconButtonDefaults.filledIconButtonColors(
                containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                contentColor = MaterialTheme.colorScheme.onSurface,
            ),
            modifier = Modifier.align(Alignment.BottomCenter).padding(8.dp).size(48.dp)
                .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(10.dp)),
        ) { Icon(Icons.Rounded.KeyboardArrowDown, "К последнему сообщению") }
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
                fontFamily = if (tool && questionStatus == null) FontFamily.Monospace else FontFamily.Default,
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
private fun RunStatus(ui: ClientState, client: ClientSession) {
    Row(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (ui.thread?.requests?.isNotEmpty() == true && ui.sending == null && ui.cancelledRun == null) {
            Icon(Icons.Rounded.Info, null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        } else {
            CircularProgressIndicator(
                Modifier.size(14.dp), strokeWidth = 1.5.dp, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Spacer(Modifier.width(8.dp))
        Text(
            ui.runLabel(), style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f),
            maxLines = 1, overflow = TextOverflow.Ellipsis, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        TextButton(
            onClick = client::cancel, enabled = ui.canCancel, shape = RoundedCornerShape(9.dp),
            modifier = Modifier.heightIn(min = 48.dp),
            colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onSurface),
        ) {
            Box(Modifier.size(12.dp).border(1.5.dp, LocalContentColor.current, RoundedCornerShape(2.dp)))
            Spacer(Modifier.width(8.dp))
            Text("Остановить")
        }
    }
}

@Composable
private fun StopButton(ui: ClientState, client: ClientSession) {
    FilledIconButton(
        onClick = client::cancel, enabled = ui.canCancel,
        shape = RoundedCornerShape(10.dp),
        colors = IconButtonDefaults.filledIconButtonColors(
            containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
            contentColor = MaterialTheme.colorScheme.onSurface,
        ),
        modifier = Modifier.size(48.dp).semantics {
            contentDescription = "Остановить задачу"
            stateDescription = ui.runLabel()
        },
    ) {
        Box(Modifier.size(14.dp).border(1.5.dp, LocalContentColor.current, RoundedCornerShape(3.dp)))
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
        if (next.setting != null) client.refreshOptions()
        panel = next
    }
    Surface(
        shape = RoundedCornerShape(14.dp), color = MaterialTheme.colorScheme.surfaceContainer,
        contentColor = MaterialTheme.colorScheme.onSurface,
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        modifier = Modifier.padding(horizontal = 12.dp, vertical = layout.composerPaddingDp.dp).fillMaxWidth(),
    ) {
        Column {
            if (layout.heightDp >= 260 && ui.attachments.isNotEmpty()) AttachmentStrip(ui, client)
            Row(Modifier.padding(end = 5.dp), verticalAlignment = Alignment.Bottom) {
                AddButton(ui, client::cancelImport) { open(ComposerPanel.ATTACHMENTS) }
                TextField(
                    value = ui.draft, onValueChange = client::edit, modifier = Modifier.weight(1f), maxLines = layout.composerLines,
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                    placeholder = {
                        Text(
                            "Сообщение для Proteus", maxLines = 1, overflow = TextOverflow.Ellipsis,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    },
                    colors = TextFieldDefaults.colors(
                        focusedContainerColor = MaterialTheme.colorScheme.surfaceContainer,
                        unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainer,
                        focusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                        unfocusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                    ),
                )
                Box(Modifier.padding(bottom = 4.dp)) {
                    if (layout.inlineStop && ui.thread?.runId != null) {
                        StopButton(ui, client)
                    } else {
                        FilledIconButton(
                            onClick = {
                                focus.clearFocus()
                                if (ui.unconfirmed) open(ComposerPanel.CONFIRM) else client.send()
                            },
                            enabled = ui.canSend && !tooLong && (ui.draft.isNotBlank() || ui.attachments.isNotEmpty()),
                            modifier = Modifier.size(48.dp), shape = RoundedCornerShape(10.dp),
                            colors = IconButtonDefaults.filledIconButtonColors(
                                containerColor = MaterialTheme.colorScheme.primary,
                                contentColor = MaterialTheme.colorScheme.onPrimary,
                                disabledContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                                disabledContentColor = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f),
                            ),
                        ) {
                            if (ui.sending == Action.SEND) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                            else Icon(Icons.AutoMirrored.Rounded.Send, "Отправить задачу", Modifier.size(21.dp))
                        }
                    }
                }
            }
            if (!layout.compact) ChatOptionsBar(ui, client, ::open)
        }
    }
    panel?.let { visible -> ComposerDialog(visible, ui, client, pick, ::open) { panel = null } }
    if (bytes > MAX_TEXT * 9 / 10) {
        Text(
            "$bytes / $MAX_TEXT байт", Modifier.fillMaxWidth().padding(end = 18.dp, bottom = 8.dp),
            style = MaterialTheme.typography.bodySmall, textAlign = TextAlign.End,
            color = if (tooLong) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
