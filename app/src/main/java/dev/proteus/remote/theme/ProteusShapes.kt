package dev.proteus.remote

import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Shapes
import androidx.compose.ui.unit.dp

// Same geometry across the transcript, composer, drawers, settings and prompts.
internal object ProteusShape {
    val control = RoundedCornerShape(6.dp)
    val radius = 14.dp
    val card = RoundedCornerShape(radius)
    val side = RoundedCornerShape(topEnd = radius, bottomEnd = radius)
    val circle = CircleShape
}

internal val ProteusShapes = Shapes(
    extraSmall = ProteusShape.control,
    small = ProteusShape.control,
    medium = ProteusShape.control,
    large = ProteusShape.card,
    extraLarge = ProteusShape.card,
)
