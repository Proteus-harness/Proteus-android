package dev.proteus.remote

// Adapted from OpenCode Android (MIT): DrawerListCellParts,
// DrawerListSessionCell, DrawerListSupportCells and ProjectIcon.
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.roundToInt

internal val AttentionColor = Color(0xffff9500)
private val RowShape = RoundedCornerShape(6.dp)

@Composable
internal fun QueueShortcut(queue: ChatFilter, count: Int, current: Boolean, choose: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 10.dp).clip(RowShape)
            .background(if (current) colors.onSurface.copy(alpha = 0.14f) else Color.Transparent)
            .clickable(role = Role.Button, onClick = choose).semantics { selected = current }
            .heightIn(min = 48.dp).padding(start = 10.dp, end = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(if (queue == ChatFilter.PENDING) Icons.Rounded.Notifications else Icons.Rounded.PlayArrow,
            null, Modifier.size(20.dp))
        Text(queue.title, Modifier.weight(1f), style = OpenCodeTextStyles.subheadline)
        Text(count.toString(), style = OpenCodeTextStyles.subheadline.copy(fontFeatureSettings = "tnum"))
    }
}

@Composable
internal fun ProjectHeader(
    first: ChatSummary, isScope: Boolean, collapsed: Boolean, actionable: Boolean,
    toggle: (() -> Unit)?, create: () -> Unit,
) {
    val tint = projectTint(first)
    val shape = RoundedCornerShape(OpenCodeRadius.sm)
    Row(
        Modifier.fillMaxWidth().padding(top = if (isScope) 14.dp else 4.dp)
            .padding(start = if (isScope) 6.dp else 20.dp, end = 4.dp)
            .heightIn(min = 48.dp).testTag("drawer-project-${first.groupKey}"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (isScope && toggle != null) IconButton(toggle) {
            Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Все проекты", Modifier.size(20.dp))
        }
        val collapsible = !isScope && toggle != null
        Row(
            Modifier.weight(1f).heightIn(min = 48.dp).then(
                if (!isScope && toggle != null) Modifier.clickable(
                    role = Role.Button, onClickLabel = if (collapsed) "Развернуть" else "Свернуть", onClick = toggle,
                ) else Modifier,
            ),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                first.projectName, style = OpenCodeTextStyles.footnote.copy(fontWeight = FontWeight.SemiBold),
                color = MaterialTheme.colorScheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false)
                    .background(tint.copy(alpha = 0.22f), shape)
                    .border(1.dp, tint.copy(alpha = 0.8f), shape)
                    .padding(horizontal = 9.dp, vertical = 4.dp).semantics { heading() },
            )
            if (collapsible) Icon(
                Icons.Rounded.KeyboardArrowDown, null, Modifier.padding(start = 5.dp)
                    .size(16.dp).rotate(if (collapsed) -90f else 0f), tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (first.project != null) IconButton(onClick = create, enabled = actionable) {
            Icon(Icons.Rounded.Add, "Новый чат в проекте ${first.projectName}", Modifier.size(20.dp))
        }
    }
}

private fun Modifier.projectRail(tint: Color?): Modifier = if (tint == null) this else drawBehind {
    drawRect(
        tint.copy(alpha = 0.8f),
        topLeft = Offset(27.dp.toPx(), 0f),
        size = Size(2.dp.toPx(), size.height),
    )
}

@Composable
internal fun ShowAllRow(first: ChatSummary, open: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().projectRail(projectTint(first))
            .padding(start = 35.dp, end = 10.dp).clip(RowShape)
            .clickable(role = Role.Button, onClick = open).heightIn(min = 48.dp)
            .padding(start = 10.dp, end = 12.dp).testTag("drawer-show-all-${first.groupKey}"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("Показать все", style = OpenCodeTextStyles.subheadline, color = colors.onSurfaceVariant, modifier = Modifier.weight(1f))
        Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null, Modifier.size(18.dp), tint = colors.onSurfaceVariant)
    }
}

@Composable
internal fun SessionCell(chat: ChatSummary, current: Boolean, group: ChatSummary?, showing: Boolean, select: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val settings = LocalAppSettings.current
    val active = chat.pending > 0 || chat.running
    val weight = when {
        current -> FontWeight.SemiBold
        active -> FontWeight.Medium
        else -> FontWeight.Normal
    }
    Row(
        Modifier.fillMaxWidth().projectRail(group?.let { projectTint(it) })
            .padding(start = if (group == null) 10.dp else 35.dp, end = 10.dp)
            .clip(RowShape).background(if (current) colors.onSurface.copy(alpha = 0.14f) else Color.Transparent)
            .clickable(role = Role.Button, onClick = select)
            .semantics {
                selected = current
                if (group == null) contentDescription = "${chat.displayTitle}, ${chat.projectName}"
                if (chat.pending > 0) stateDescription = "Ждёт ответа: ${chat.pending}"
                else if (chat.running) stateDescription = "В работе"
            }
            .heightIn(min = 48.dp).padding(start = 10.dp, end = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(9.dp),
    ) {
        if (group == null && settings.showProjectIcons) ProjectTile(chat)
        Text(
            chat.displayTitle, Modifier.weight(1f), style = OpenCodeTextStyles.subheadline,
            fontWeight = weight, maxLines = 1, overflow = TextOverflow.Ellipsis,
            color = colors.onSurface.copy(alpha = if (current || active || settings.highContrast) 1f else 0.86f),
        )
        when {
            chat.pending > 0 -> Icon(Icons.Rounded.Notifications, null, Modifier.size(17.dp), tint = AttentionColor)
            chat.running -> ActivityRing(showing, settings.highContrast)
            chat.updated > 0 -> Text(
                timestamp(chat.updated), color = colors.onSurfaceVariant,
                style = OpenCodeTextStyles.caption1.copy(fontFeatureSettings = "tnum"), maxLines = 1,
            )
        }
    }
}

@Composable
private fun ActivityRing(showing: Boolean, opaqueTail: Boolean) {
    val color = MaterialTheme.colorScheme.onSurfaceVariant
    val tail = if (opaqueTail) color else color.copy(alpha = 0f)
    val rotation = if (showing) {
        rememberInfiniteTransition(label = "running").animateFloat(
            0f, 360f, infiniteRepeatable(tween(1_200, easing = LinearEasing)), label = "ring",
        )
    } else null
    Canvas(Modifier.size(14.dp).clearAndSetSemantics {}) {
        val inset = 0.9.dp.toPx()
        val brush = Brush.sweepGradient(0f to tail, 0.72f to color, 0.78f to color, 0.9f to tail, center = center)
        rotate(degrees = rotation?.value ?: 0f) {
            drawArc(
                brush = brush, startAngle = 0f, sweepAngle = 360f * 0.72f, useCenter = false,
                topLeft = Offset(inset, inset), size = Size(size.width - inset * 2, size.height - inset * 2),
                style = Stroke(width = 1.8.dp.toPx(), cap = StrokeCap.Round),
            )
        }
    }
}

@Composable
private fun projectPalette(chat: ChatSummary): ProjectAvatarPalette {
    val dark = MaterialTheme.colorScheme.surfaceContainerLow.luminance() < 0.5f
    // Desktop provides a hue, while OpenCode projects have one named palette key.
    val key = when (chat.hue) {
        null -> null
        in 15..41 -> "orange"
        in 42..75 -> "yellow"
        in 76..164 -> "green"
        in 165..203 -> "cyan"
        in 204..249 -> "blue"
        in 250..293 -> "purple"
        in 294..344 -> "pink"
        else -> "red"
    }
    return ProjectAvatarPalette.resolve(key, dark)
}

@Composable
private fun projectTint(chat: ChatSummary): Color {
    val palette = projectPalette(chat)
    return if (MaterialTheme.colorScheme.surfaceContainerLow.luminance() < 0.5f) palette.border else palette.background
}

@Composable
private fun ProjectTile(chat: ChatSummary) {
    val side = DrawerListProjectTile.side(20.dp, LocalDensity.current.fontScale)
    val shape = RoundedCornerShape(5.5.dp * (side / 20.dp))
    val palette = projectPalette(chat)
    val name = chat.projectName.trim()
    val initial = remember(name) { name.substring(0, name.offsetByCodePoints(0, 1)).uppercase().take(2) }
    Box(
        Modifier.size(side).shadow(1.dp, shape).clip(shape).background(palette.background)
            .background(Brush.verticalGradient(listOf(Color.White.copy(alpha = 0.24f), Color.Transparent)))
            .border(1.dp, palette.border, shape).clearAndSetSemantics {},
        contentAlignment = Alignment.Center,
    ) { TileInitial(initial, palette.foreground, side) }
}

private object DrawerListProjectTile {
    /**
     * The tile's side at the current font scale: a little larger from XXXL. These are the content
     * size categories' body sizes over Large (17 pt): XXXL 23 (≈1.35), AX Medium 28 (≈1.65), AX
     * Extra Large 40 (≈2.35).
     */
    fun side(base: Dp, fontScale: Float): Dp = when {
        fontScale >= 40f / 17f -> base + 4.dp
        fontScale >= 28f / 17f -> base + 3.dp
        fontScale >= 23f / 17f -> base + 2.dp
        else -> base
    }
}

@Composable
private fun TileInitial(initial: String, color: Color, side: Dp) {
    val density = LocalDensity.current
    // A fixed size from the tile's side (which already follows the font scale).
    val fontSize = with(density) { (side.value * 0.55f).roundToInt().dp.toSp() }
    val shadowBlur = with(density) { 2.dp.toPx() }
    Text(
        text = initial,
        color = color,
        textAlign = TextAlign.Center,
        maxLines = 1,
        style = TextStyle(
            fontSize = fontSize,
            fontWeight = FontWeight.SemiBold,
            fontFeatureSettings = "tnum",
            shadow = Shadow(color = Color.Black.copy(alpha = 0.2f), offset = Offset.Zero, blurRadius = shadowBlur),
        ),
    )
}

@Immutable
private data class ProjectAvatarPalette(val background: Color, val border: Color, val foreground: Color) {
    companion object {
        fun resolve(colorKey: String?, isDark: Boolean): ProjectAvatarPalette {
            val key = colorKey?.trim()?.lowercase()
            val normalized = when (key) {
                "mint" -> "cyan"
                "lime" -> "green"
                else -> key
            }
            val white = Color.White
            return when (normalized) {
                "orange" -> if (isDark) ProjectAvatarPalette(hex(0x723d22), hex(0xff8648), white)
                else ProjectAvatarPalette(hex(0xee7330), hex(0xd16427), white)
                "yellow" -> if (isDark) ProjectAvatarPalette(hex(0x68552b), hex(0xe7af36), white)
                else ProjectAvatarPalette(hex(0xe7af36), hex(0xcb9f34), white)
                "cyan" -> if (isDark) ProjectAvatarPalette(hex(0x005a6e), hex(0x0096b8), white)
                else ProjectAvatarPalette(hex(0x0096b8), hex(0x007d9b), white)
                "green" -> if (isDark) ProjectAvatarPalette(hex(0x196130), hex(0x49c970), white)
                else ProjectAvatarPalette(hex(0x2eaf5a), hex(0x198b43), white)
                "red" -> if (isDark) ProjectAvatarPalette(hex(0x7a1f23), hex(0xd92e3c), white)
                else ProjectAvatarPalette(hex(0xd92e3c), hex(0xb82d35), white)
                "pink" -> if (isDark) ProjectAvatarPalette(hex(0x8c2d61), hex(0xe4429e), white)
                else ProjectAvatarPalette(hex(0xe4429e), hex(0xc83d8b), white)
                "blue" -> if (isDark) ProjectAvatarPalette(hex(0x263fa9), hex(0x7698fd), white)
                else ProjectAvatarPalette(hex(0x3250df), hex(0x2c47c8), white)
                "purple" -> if (isDark) ProjectAvatarPalette(hex(0x361f83), hex(0x7152f4), white)
                else ProjectAvatarPalette(hex(0x623be2), hex(0x5230c2), white)
                // Muted Monochrome (`DESKTOP_GRAY`): #5c5c5c background, #aeaeae (dark) / #3a3a3a (light) inner border.
                else -> if (isDark) ProjectAvatarPalette(hex(0x5c5c5c), hex(0xaeaeae), white)
                else ProjectAvatarPalette(hex(0x5c5c5c), hex(0x3a3a3a), white)
            }
        }

        fun hex(rgb: Int, alpha: Float = 1f): Color = Color(
            red = ((rgb shr 16) and 0xff) / 255f,
            green = ((rgb shr 8) and 0xff) / 255f,
            blue = (rgb and 0xff) / 255f,
            alpha = alpha,
        )
    }
}

private fun timestamp(millis: Long): String {
    if (millis <= 0) return ""
    val date = Instant.ofEpochMilli(millis).atZone(ZoneId.systemDefault())
    val today = LocalDate.now()
    if (date.toLocalDate() == today.minusDays(1)) return "Вчера"
    val pattern = when {
        date.toLocalDate() == today -> "HH:mm"
        date.year == today.year -> "d MMM"
        else -> "dd.MM.yy"
    }
    return date.format(DateTimeFormatter.ofPattern(pattern, Locale.forLanguageTag("ru")))
}
