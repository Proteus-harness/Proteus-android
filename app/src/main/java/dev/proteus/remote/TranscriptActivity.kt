package dev.proteus.remote

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

// OpenCode's inline tool group, using only the metadata sent by Proteus Desktop.
@Composable
internal fun ToolActivity(steps: List<Message>, expandedByDefault: Boolean) {
    var expanded by rememberSaveable(expandedByDefault) { mutableStateOf(expandedByDefault) }
    val colors = MaterialTheme.colorScheme
    val caption = remember(steps) { steps.activityLabel() }
    Column(Modifier.fillMaxWidth().animateContentSize()) {
        Row(
            Modifier.fillMaxWidth().clickable(role = Role.Button) { expanded = !expanded }
                .semantics { stateDescription = if (expanded) "Развёрнуто" else "Свёрнуто" }
                .heightIn(min = 36.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (steps.any { it.streaming }) {
                CircularProgressIndicator(Modifier.size(13.dp), color = colors.onSurfaceVariant, strokeWidth = 1.5.dp)
            }
            Text(
                caption, Modifier.weight(1f, fill = false), style = MaterialTheme.typography.bodyMedium,
                color = if (steps.any { it.stepFailed }) colors.error else colors.onSurfaceVariant,
                maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            Icon(
                if (expanded) Icons.Rounded.KeyboardArrowUp else Icons.Rounded.KeyboardArrowDown,
                null, Modifier.size(16.dp), colors.onSurfaceVariant,
            )
        }
        if (expanded) {
            Surface(
                color = colors.surfaceContainerLow, contentColor = colors.onSurfaceVariant,
                border = BorderStroke(0.5.dp, colors.outlineVariant), shape = RoundedCornerShape(8.dp),
            ) {
                Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp)) {
                    for (step in steps) {
                        Row(
                            Modifier.fillMaxWidth().padding(vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            StepIcon(step)
                            SelectionContainer(Modifier.weight(1f)) {
                                Text(
                                    step.detailText(), fontFamily = OpenCodeFonts.monospace,
                                    style = MaterialTheme.typography.bodySmall,
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun StepIcon(step: Message) {
    val size = Modifier.size(16.dp)
    when {
        step.stepFailed -> Icon(Icons.Rounded.Warning, null, size, MaterialTheme.colorScheme.error)
        step.streaming || step.stepStatus == "running" -> CircularProgressIndicator(size, strokeWidth = 1.5.dp)
        step.stepStatus in setOf("completed", "done") -> Icon(Icons.Rounded.Check, null, size)
        else -> Text("·", size, style = MaterialTheme.typography.bodySmall)
    }
}
