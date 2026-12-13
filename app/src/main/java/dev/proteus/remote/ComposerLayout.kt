package dev.proteus.remote

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

// Adapted from OpenCode's feature/session/ComposerViews.kt (MIT).
// Keep the same focused field as it moves above the model picker.
// The visual bar is 56 dp with padding. Both buttons retain 48 dp targets.
@Composable
internal fun ComposerLayout(
    expanded: Boolean,
    input: @Composable () -> Unit,
    leading: @Composable () -> Unit,
    trailing: @Composable () -> Unit,
) {
    val transition = animateFloatAsState(
        if (expanded) 1f else 0f, animationSpec = tween(180), label = "composer",
    )
    Layout(
        modifier = Modifier.fillMaxWidth(),
        content = {
            Box { input() }
            Box { leading() }
            Box { trailing() }
        },
    ) { children, constraints ->
        val progress = transition.value
        val width = constraints.maxWidth
        val target = 48.dp.roundToPx()
        val trailingControl = children[2].measure(Constraints.fixed(target, target))
        val leadingWidth = (width - target - 4.dp.roundToPx()).coerceAtLeast(target)
        val leadingControls = children[1].measure(Constraints(maxWidth = leadingWidth, maxHeight = target))
        val inputX = (52.dp.toPx() - 41.dp.toPx() * progress).roundToInt()
        val right = ((4.dp.toPx() + target) * (1 - progress) + 11.dp.toPx() * progress).roundToInt()
        val inputWidth = (width - inputX - right).coerceAtLeast(0)
        val reserve = (70.dp.toPx() * progress).roundToInt()
        val field = children[0].measure(
            Constraints(
                minWidth = inputWidth, maxWidth = inputWidth,
                maxHeight = (constraints.maxHeight - reserve).coerceAtLeast(0),
            ),
        )
        val closedHeight = maxOf(target, field.height)
        val height = (closedHeight * (1 - progress) + field.height * progress + reserve)
            .roundToInt().coerceIn(constraints.minHeight, constraints.maxHeight)
        val y = ((closedHeight - field.height) * 0.5f * (1 - progress) + 10.dp.toPx() * progress).roundToInt()
        layout(width, height) {
            leadingControls.placeRelative(0, height - leadingControls.height)
            trailingControl.placeRelative(width - target, height - target)
            field.placeRelative(inputX, y)
        }
    }
}
