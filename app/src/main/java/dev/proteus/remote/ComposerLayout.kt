package dev.proteus.remote

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp

// Adapted from OpenCode's feature/session/ComposerViews.kt (MIT).
// Keep the same input node and focus when a short window requires one row.
@Composable
internal fun ComposerLayout(
    layout: ThreadLayout,
    input: @Composable () -> Unit,
    leading: @Composable () -> Unit,
    trailing: @Composable () -> Unit,
) {
    Layout(
        modifier = Modifier.fillMaxWidth(),
        content = {
            Box { input() }
            Box { leading() }
            Box { trailing() }
        },
    ) { children, constraints ->
        val width = constraints.maxWidth
        val target = 48.dp.roundToPx()
        // The stop button remains independent of the send-to-queue action.
        val trailingControl = children[2].measure(Constraints(maxWidth = 2 * target, maxHeight = target))
        val leadingWidth = (width - trailingControl.width - 4.dp.roundToPx()).coerceAtLeast(target)
        val leadingControls = children[1].measure(Constraints(maxWidth = leadingWidth, maxHeight = target))
        val gap = 4.dp.roundToPx()
        val start = if (layout.inlineStop) leadingControls.width + gap else 10.dp.roundToPx()
        val end = if (layout.inlineStop) trailingControl.width + gap else start
        val inputWidth = (width - start - end).coerceAtLeast(0)
        val reserve = layout.composerReserveDp.dp.roundToPx()
        val field = children[0].measure(
            Constraints(
                minWidth = inputWidth, maxWidth = inputWidth,
                maxHeight = (constraints.maxHeight - reserve).coerceAtLeast(0),
            ),
        )
        val height = maxOf(target, field.height + reserve).coerceIn(constraints.minHeight, constraints.maxHeight)
        val inputY = if (layout.inlineStop) (height - field.height) / 2 else 6.dp.roundToPx()
        layout(width, height) {
            leadingControls.placeRelative(0, height - leadingControls.height)
            trailingControl.placeRelative(width - trailingControl.width, height - trailingControl.height)
            field.placeRelative(start, inputY)
        }
    }
}
