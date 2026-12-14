package dev.proteus.remote

import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException

// Only the active conversation owns these, independently of the chat preview cache.
internal class CallDetails {
    private val completed = linkedMapOf<Pair<String, String>, ToolDetail>()

    suspend fun read(call: Message, watch: String, fetch: suspend (String, String) -> ToolDetail): ToolDetail {
        val key = watch to call.id
        if (!call.stepRunning) completed[key]?.let { return it }
        val result = fetch(watch, call.id)
        if (!call.stepRunning && call.stepStatus in setOf("done", "completed", "failed", "error")) {
            completed[key] = result
            if (completed.size > 8) completed.remove(completed.keys.first())
        }
        return result
    }
}

@Composable
internal fun ToolPreview(
    call: Message, status: String, live: Boolean, details: CallDetails,
    fetch: suspend (String, String) -> ToolDetail,
) {
    val watch = call.toolLayout?.watch
    var detail by remember(watch, call.id) { mutableStateOf<ToolDetail?>(null) }
    var failed by remember(watch, call.id) { mutableStateOf(false) }
    var attempt by remember { mutableIntStateOf(0) }
    LaunchedEffect(live, watch, call.id, call.stepStatus, call.stepRunning, attempt) {
        if (watch == null || !live) return@LaunchedEffect
        failed = false
        try {
            detail = details.read(call, watch, fetch)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            failed = true
        }
    }
    val result = detail
    val colors = MaterialTheme.colorScheme
    Column(Modifier.fillMaxWidth().padding(start = 21.dp, end = 2.dp, bottom = 5.dp)
        .animateContentSize(tween(220), alignment = Alignment.TopStart),
        verticalArrangement = Arrangement.spacedBy(5.dp)) {
        if (result != null) {
            if (result.subject.isNotBlank()) DetailBlock(result.subject, call.callName == "apply_patch")
            if (result.output.isNotBlank()) DetailBlock(result.output, false)
            if (result.truncated) Text("Продолжение на компьютере", style = MaterialTheme.typography.labelMedium,
                color = colors.onSurfaceVariant)
        }
        if (failed && live) {
            TextButton({ attempt++ }, shape = ProteusShape.control) { Text("Повторить загрузку") }
        } else if (result == null || result.output.isBlank() && result.subject.isBlank()) {
            val lines = call.toolLayout?.lines?.let { " · Строк вывода: $it" }.orEmpty()
            Text(status + lines, style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
        }
    }
}

@Composable
private fun DetailBlock(text: String, patch: Boolean) {
    val colors = MaterialTheme.colorScheme
    var full by remember { mutableStateOf(false) }
    var long by remember(text) { mutableStateOf(false) }
    val value = remember(text, patch, colors) {
        buildAnnotatedString {
            if (!patch) append(text)
            else text.lineSequence().forEachIndexed { index, line ->
                if (index > 0) append('\n')
                val color = when {
                    line.startsWith('+') -> colors.tertiary
                    line.startsWith('-') -> colors.error
                    line.startsWith("***") || line.startsWith("@@") -> colors.secondary
                    else -> colors.onSurface
                }
                withStyle(SpanStyle(color = color)) { append(line) }
            }
        }
    }
    val surface = colors.surfaceContainer
    Surface(shape = ProteusShape.card, color = surface) {
        Column(Modifier.fillMaxWidth().animateContentSize(tween(230))) {
            Box(Modifier.fillMaxWidth()) {
                SelectionContainer {
                    Text(value, Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
                        style = MaterialTheme.typography.bodySmall, fontFamily = OpenCodeFonts.monospace,
                        color = colors.onSurface, maxLines = if (full) Int.MAX_VALUE else 6,
                        onTextLayout = { if (!full && it.hasVisualOverflow != long) long = it.hasVisualOverflow })
                }
                if (long && !full) Box(Modifier.fillMaxWidth().height(28.dp).align(Alignment.BottomCenter)
                    .background(Brush.verticalGradient(listOf(Color.Transparent, surface))))
            }
            if (long) Row(Modifier.fillMaxWidth().clip(ProteusShape.control)
                .clickable(role = Role.Button) { full = !full }.heightIn(min = 34.dp).padding(horizontal = 7.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                Icon(Icons.Rounded.KeyboardArrowDown, null, Modifier.size(15.dp).rotate(if (full) 180f else 0f),
                    tint = colors.onSurfaceVariant)
                Text(if (full) "Свернуть" else "Показать больше", style = MaterialTheme.typography.bodySmall,
                    color = colors.onSurfaceVariant)
            }
        }
    }
}
