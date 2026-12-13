package dev.proteus.remote

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

@Composable
fun PromptDialog(pending: Pending, ui: ClientState, client: ClientSession) {
    if (pending is Pending.OnDesktop) return
    val dismiss = { if (ui.sending == null) client.prompt(null) }
    val heading = when {
        pending is Pending.Input -> pending.heading()
        pending is Pending.Approval && pending.isQuestion -> "Разрешить задать вопрос?"
        else -> "Подтверждение"
    }
    Dialog(onDismissRequest = dismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        BoxWithConstraints(
            Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing),
            contentAlignment = Alignment.BottomCenter,
        ) {
            val compact = maxHeight < 320.dp
            Spacer(Modifier.matchParentSize().clickable(
                enabled = ui.sending == null, onClickLabel = "Закрыть", onClick = dismiss,
            ))
            Surface(
                modifier = Modifier.widthIn(max = 560.dp).padding(8.dp).fillMaxWidth(),
                color = MaterialTheme.colorScheme.surfaceContainerLowest,
                contentColor = MaterialTheme.colorScheme.onSurface,
                shape = RoundedCornerShape(16.dp),
                border = BorderStroke(0.5.dp, MaterialTheme.colorScheme.outlineVariant),
            ) {
                Column(Modifier.padding(horizontal = if (compact) 12.dp else 16.dp, vertical = if (compact) 4.dp else 8.dp)) {
                    if (!compact) PromptHeader(heading, ui.sending == null, dismiss)
                    // Keep the decision buttons outside the scrolling content.
                    // With a short IME viewport even the header can scroll away.
                    Column(
                        Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        if (compact) PromptHeader(heading, ui.sending == null, dismiss)
                        ui.notice?.let { Notice(it) { client.notice(null) } }
                        when (pending) {
                            is Pending.Approval -> ApprovalDetails(pending)
                            is Pending.Input -> pending.questions.forEach { q ->
                                QuestionField(
                                    q, ui.answers[q.id] ?: Answer(), ui.actionable,
                                    header = q.visibleHeader(heading),
                                ) { client.answer(q.id, it) }
                            }
                            else -> Unit
                        }
                    }
                    Spacer(Modifier.height(if (compact) 4.dp else 12.dp))
                    PromptButtons(pending, ui, client)
                }
            }
        }
    }
}

@Composable
private fun PromptHeader(heading: String, enabled: Boolean, dismiss: () -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(
            heading, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold,
            modifier = Modifier.weight(1f),
            maxLines = 2, overflow = TextOverflow.Ellipsis,
        )
        IconButton(onClick = dismiss, enabled = enabled, modifier = Modifier.size(48.dp)) {
            Icon(Icons.Rounded.Close, "Закрыть", Modifier.size(20.dp))
        }
    }
}

@Composable
private fun ApprovalDetails(pending: Pending.Approval) {
    if (pending.isQuestion) {
        Text(
            remember(pending) { pending.preview() },
            style = MaterialTheme.typography.bodyLarge, maxLines = 3, overflow = TextOverflow.Ellipsis,
        )
        Text(
            "Действие на компьютере", style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    Surface(
        shape = RoundedCornerShape(12.dp),
        color = MaterialTheme.colorScheme.surfaceContainer, contentColor = MaterialTheme.colorScheme.onSurface,
    ) {
        SelectionContainer {
            Column(Modifier.fillMaxWidth().padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                if (pending.title.isNotBlank()) {
                    Text(pending.title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
                }
                Text(pending.detail, style = MaterialTheme.typography.bodySmall, fontFamily = OpenCodeFonts.monospace)
            }
        }
    }
    Text(
        "Разрешение действует только для этого действия.",
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun PromptButtons(pending: Pending, ui: ClientState, client: ClientSession) {
    if (pending is Pending.Approval) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(
                onClick = { client.decide(false) }, enabled = ui.actionable,
                shape = RoundedCornerShape(9.dp),
                colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.onSurface),
                modifier = Modifier.weight(1f).heightIn(min = 48.dp), contentPadding = PaddingValues(8.dp),
            ) { Text("Отклонить") }
            Button(
                onClick = { client.decide(true) }, enabled = ui.actionable,
                shape = RoundedCornerShape(9.dp),
                modifier = Modifier.weight(1.3f).heightIn(min = 48.dp), contentPadding = PaddingValues(8.dp),
            ) { Text("Разрешить один раз") }
        }
    } else if (pending is Pending.Input) {
        val complete = pending.questions.all { q -> (ui.answers[q.id] ?: Answer()).values(q).isNotEmpty() }
        Button(
            client::submit, Modifier.fillMaxWidth().heightIn(min = 48.dp), enabled = complete && ui.actionable,
            shape = RoundedCornerShape(9.dp),
        ) { Text(if (ui.sending == Action.ANSWER) "Отправляем…" else "Отправить ответ") }
    }
}

@Composable
private fun QuestionField(
    question: Question, answer: Answer, enabled: Boolean, header: String?, update: (Answer) -> Unit,
) {
    Column(Modifier.fillMaxWidth()) {
        if (header != null) {
            Text(header, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Text(question.question, style = MaterialTheme.typography.bodyLarge)
        if (question.multiple) {
            Text(
                "Можно выбрать несколько вариантов", style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Spacer(Modifier.height(6.dp))
        question.options.forEach { option ->
            OptionRow(option, answer.choices.contains(option.label), question.multiple, enabled) {
                update(answer.select(option.label, question.multiple))
            }
        }
        if (question.other && question.options.isNotEmpty()) {
            OptionRow(Choice("Свой ответ", ""), answer.free, question.multiple, enabled) {
                update(answer.selectFree(question.multiple))
            }
        }
        if (question.options.isEmpty() || answer.free) {
            OutlinedTextField(
                value = answer.text, onValueChange = { update(answer.copy(text = it)) },
                label = { Text("Ваш ответ") }, enabled = enabled, maxLines = 5,
                modifier = Modifier.fillMaxWidth(), shape = RoundedCornerShape(10.dp),
                colors = OutlinedTextFieldDefaults.colors(
                    focusedContainerColor = MaterialTheme.colorScheme.surfaceContainer,
                    unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainer,
                    focusedBorderColor = MaterialTheme.colorScheme.secondary,
                    unfocusedBorderColor = MaterialTheme.colorScheme.outlineVariant,
                ),
            )
        }
    }
}

@Composable
private fun OptionRow(option: Choice, checked: Boolean, multiple: Boolean, enabled: Boolean, click: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(vertical = 2.dp).clip(RoundedCornerShape(10.dp))
            .then(if (checked) Modifier.background(MaterialTheme.colorScheme.surfaceContainerHigh) else Modifier)
            .clickable(enabled = enabled, role = if (multiple) Role.Checkbox else Role.RadioButton, onClick = click)
            .semantics { selected = checked }
            .heightIn(min = 50.dp).padding(horizontal = 10.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (multiple) Checkbox(checked, onCheckedChange = null, enabled = enabled)
        else RadioButton(checked, onClick = null, enabled = enabled)
        Spacer(Modifier.width(12.dp))
        Column {
            Text(option.label, style = MaterialTheme.typography.bodyLarge)
            if (option.description.isNotBlank()) {
                Text(
                    option.description, style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant, overflow = TextOverflow.Visible,
                )
            }
        }
    }
}
