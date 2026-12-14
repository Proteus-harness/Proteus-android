package dev.proteus.remote

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.roundToInt

// Same order and implicit default as packages/model/src/settings.rs in Desktop extensions.
internal fun SessionSetting.effortSteps(): List<SessionOption> =
    options.filterNot { it.value == "_default" || it.value.isEmpty() }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun EffortSteps(field: SessionSetting, enabled: Boolean, choose: (SessionOption) -> Unit) {
    val steps = remember(field) { field.effortSteps() }
    val selected = steps.indexOfFirst { it.value == field.value }
    var preview by remember(field, enabled) { mutableIntStateOf(-1) }
    val index = if (preview >= 0) preview else selected
    val label = steps.getOrNull(index)?.name ?: "Уровень выбирает провайдер"
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(label, style = MaterialTheme.typography.labelMedium)
        Box(contentAlignment = Alignment.Center) {
            LevelTrack(index, steps.size, enabled)
            // Keep the platform slider's drag, keyboard and accessibility actions. The
            // invisible 28 dp thumb aligns the two end positions with the Desktop track.
            Slider(
                modifier = Modifier.fillMaxWidth().height(40.dp).semantics {
                    contentDescription = "Глубина рассуждений"
                    stateDescription = label
                },
                enabled = enabled,
                value = index.coerceAtLeast(0).toFloat(),
                valueRange = 0f..steps.lastIndex.toFloat(),
                steps = steps.size - 2,
                onValueChange = { preview = it.roundToInt().coerceIn(steps.indices) },
                onValueChangeFinished = {
                    if (enabled && (preview >= 0 || selected < 0)) choose(steps[preview.coerceAtLeast(0)])
                    preview = -1
                },
                thumb = { Spacer(Modifier.size(28.dp)) },
                track = { Spacer(Modifier.fillMaxWidth().height(28.dp)) },
            )
        }
    }
}

// Geometry from Proteus-desktop/src/ui/extensions/declarative/steps.rs.
@Composable
private fun LevelTrack(index: Int, count: Int, enabled: Boolean) {
    val colors = MaterialTheme.colorScheme
    val rest = colors.onSurface.copy(alpha = 0.1f).compositeOver(colors.surfaceContainer)
    val fill = if (enabled) colors.secondaryContainer else colors.outline
    val thumb = if (fill.luminance() > 0.24f) Color(0xff4b4b4b) else Color.White
    val shown by animateFloatAsState(index.coerceAtLeast(0).toFloat(), tween(100), label = "effort")
    Canvas(Modifier.fillMaxWidth().height(28.dp)) {
        val edge = size.height / 2
        val unit = (size.width - size.height) / (count - 1)
        val x = edge + unit * shown
        val corner = CornerRadius(8.dp.toPx())
        drawRoundRect(rest, cornerRadius = corner)
        if (index >= 0) drawRoundRect(fill, size = Size(x + edge, size.height), cornerRadius = corner)
        for (step in 0 until count) {
            val at = edge + unit * step
            if (index >= 0 && abs(at - x) < edge) continue
            val tick = if (index >= 0 && at < x) thumb else colors.onSurfaceVariant
            drawRect(tick, Offset(at - 1.dp.toPx(), edge - 5.dp.toPx()), Size(2.dp.toPx(), 10.dp.toPx()))
        }
        if (index >= 0) {
            val inset = 3.dp.toPx()
            val side = size.height - 2 * inset
            drawRoundRect(thumb, Offset(x - side / 2, inset), Size(side, side), CornerRadius(5.dp.toPx()))
        }
    }
}
