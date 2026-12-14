package dev.proteus.remote

import androidx.compose.animation.*
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

// Proteus Desktop: chat/tool_chain.rs, tool_chain/nesting.rs and tool_row.rs.
@Composable
internal fun ToolActivity(steps: List<Message>, expandedByDefault: Boolean) {
    val fold = steps.size > 1 || steps.first().toolLayout?.chain != null
    var open by rememberSaveable(expandedByDefault) { mutableStateOf(expandedByDefault) }
    val rows = remember(steps) { callRows(steps) }
    val opened = remember(expandedByDefault) { mutableStateMapOf<Int, Boolean>() }
    Column(Modifier.fillMaxWidth()) {
        if (fold) {
            CallHeader(steps.chainTitle(open), steps.chainStatus(), open, null, null) {
                if (!open) opened.clear()
                open = !open
            }
        }
        Reveal(!fold || open) {
            Column(Modifier.fillMaxWidth().padding(start = if (fold) 12.dp else 0.dp)) {
                for (row in rows) key(row.call.id, row.index) {
                    val visible = row.parents.all { opened[it] == true }
                    val call = row.call
                    val info = call.toolLayout
                    val children = if (call.toolName == "code_mode")
                        rows.count { it.parents.lastOrNull() == row.index } else 0
                    val nested = info?.calls?.takeIf { it > 0 } ?: children
                    val expanded = opened[row.index] == true
                    Reveal(visible) {
                        Column(Modifier.padding(start = (12 * row.depth).dp)) {
                            val status = if (call.stepRunning) "running" else call.stepStatus
                            CallHeader(call.callName, status, expanded, info?.patch, nested) {
                                if (expanded) rows.filter { row.index in it.parents }.forEach { opened.remove(it.index) }
                                opened[row.index] = !expanded
                            }
                            Reveal(expanded && children == 0) {
                                val lines = info?.lines?.let { " · Строк вывода: $it" }.orEmpty()
                                Text(statusLabel(status) + lines, Modifier.padding(start = 22.dp, bottom = 6.dp),
                                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Reveal(visible: Boolean, body: @Composable () -> Unit) {
    AnimatedVisibility(
        visible,
        enter = expandVertically(tween(165), expandFrom = Alignment.Top) + fadeIn(tween(130)),
        exit = shrinkVertically(tween(145), shrinkTowards = Alignment.Top) + fadeOut(tween(105)),
    ) { body() }
}

@Composable
private fun CallHeader(
    label: String, status: String, open: Boolean, patch: Pair<Int, Int>?, count: Int?, toggle: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val muted = colors.onSurfaceVariant
    val angle by animateFloatAsState(if (open) 90f else 0f, tween(145), label = "tool-chevron")
    Row(
        Modifier.fillMaxWidth().clip(MaterialTheme.shapes.small).clickable(role = Role.Button, onClick = toggle)
            .semantics { stateDescription = if (open) "Развёрнуто" else "Свёрнуто" }
            .heightIn(min = 32.dp).padding(horizontal = 3.dp, vertical = 3.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp),
    ) {
        val size = Modifier.size(15.dp)
        val desc = statusLabel(status)
        when (status) {
            "running", "approved", "pending" -> CircularProgressIndicator(size, color = colors.secondary, strokeWidth = 1.5.dp)
            "done", "completed" -> Icon(Icons.Rounded.Check, desc, size, colors.tertiary)
            "waiting_approval", "waiting_input" -> Icon(Icons.Rounded.Notifications, desc, size, AttentionColor)
            "failed", "error", "blocked", "denied" -> Icon(Icons.Rounded.Close, desc, size, colors.error)
            else -> Icon(Icons.Rounded.Warning, desc, size, muted)
        }
        Text(label, Modifier.weight(1f, fill = false), color = muted, style = MaterialTheme.typography.bodySmall,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (patch != null && (patch.first != 0 || patch.second != 0)) {
            Text("+${patch.first}", style = MaterialTheme.typography.labelMedium, color = colors.tertiary)
            Text("−${patch.second}", style = MaterialTheme.typography.labelMedium, color = colors.error)
        }
        if (count != null && count > 0) Text("Вызовов: $count", color = muted, style = MaterialTheme.typography.labelMedium)
        Icon(Icons.Rounded.KeyboardArrowRight, null, Modifier.size(15.dp).rotate(angle), muted)
    }
}

private fun statusLabel(status: String): String = when (status) {
    "done", "completed" -> "Выполнено"
    "failed", "error" -> "Ошибка"
    "blocked", "denied" -> "Отклонено"
    "waiting_approval" -> "Нужно разрешение"
    "waiting_input" -> "Ожидает ответа"
    "running", "approved", "pending" -> "В работе"
    "interrupted", "cancelled", "canceled" -> "Остановлено"
    else -> status.ifBlank { "Нет данных" }
}
