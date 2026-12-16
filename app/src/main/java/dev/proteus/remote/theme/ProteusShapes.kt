package dev.proteus.remote

import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp

internal fun proteusShapes(corners: Corners): Shapes {
    val control = RoundedCornerShape((corners.dp * 6f / 14).dp)
    val card = RoundedCornerShape(corners.dp.dp)
    return Shapes(extraSmall = control, small = control, medium = control, large = card, extraLarge = card)
}

// Use the same geometry for explicit surfaces and Material components.
internal object ProteusShape {
    val control @Composable get() = MaterialTheme.shapes.small as RoundedCornerShape
    val card @Composable get() = MaterialTheme.shapes.large as RoundedCornerShape
    val side @Composable get() = LocalAppSettings.current.corners.dp.dp.let {
        RoundedCornerShape(topEnd = it, bottomEnd = it)
    }
    val circle = CircleShape
}
