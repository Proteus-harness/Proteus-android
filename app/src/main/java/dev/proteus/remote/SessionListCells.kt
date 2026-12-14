package dev.proteus.remote

// Adapted from OpenCode Android (MIT): DrawerListCellParts,
// DrawerListSessionCell and DrawerListSupportCells. Project folders use Desktop sessions.rs.
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

internal val AttentionColor = Color(0xffff9500)
private val RowShape = RoundedCornerShape(6.dp)

@Composable
internal fun QueueShortcut(queue: ChatFilter, count: Int, current: Boolean, choose: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier.clip(RowShape).background(if (current) colors.surfaceContainerHigh else Color.Transparent)
            .clickable(role = Role.Button, onClick = choose).semantics { selected = current }
            .heightIn(min = 40.dp).padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(if (queue == ChatFilter.PENDING) Icons.Rounded.Notifications else Icons.Rounded.PlayArrow,
            null, Modifier.size(16.dp), tint = if (current) colors.onSurface else colors.onSurfaceVariant)
        Text(
            "${queue.title} · $count", style = MaterialTheme.typography.labelMedium,
            color = if (current) colors.onSurface else colors.onSurfaceVariant,
        )
    }
}

@Composable
internal fun ProjectHeader(
    first: ChatSummary, isScope: Boolean, collapsed: Boolean, actionable: Boolean,
    toggle: (() -> Unit)?, create: () -> Unit,
) {
    val showProjectIcons = LocalAppSettings.current.showProjectIcons
    Row(
        Modifier.fillMaxWidth().padding(top = if (isScope) 6.dp else 4.dp)
            .padding(start = if (isScope) 4.dp else 16.dp, end = 4.dp)
            .heightIn(min = 40.dp).testTag("drawer-project-${first.groupKey}"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (isScope && toggle != null) IconButton(toggle, Modifier.size(40.dp)) {
            Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Все проекты", Modifier.size(20.dp))
        }
        val collapsible = !isScope && toggle != null
        Row(
            Modifier.weight(1f).heightIn(min = 40.dp).then(
                if (!isScope && toggle != null) Modifier.clickable(
                    role = Role.Button, onClickLabel = if (collapsed) "Развернуть" else "Свернуть", onClick = toggle,
                ) else Modifier,
            ),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (showProjectIcons) {
                ProjectFolder(first, collapsed)
                Spacer(Modifier.width(7.dp))
            }
            Text(
                first.projectName, style = MaterialTheme.typography.bodyMedium,
                color = if (collapsed) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
                maxLines = 1, overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false).semantics { heading() },
            )
            if (collapsible && !showProjectIcons) Icon(
                Icons.Rounded.KeyboardArrowDown, null, Modifier.padding(start = 5.dp)
                    .size(16.dp).rotate(if (collapsed) -90f else 0f), tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (first.project != null) IconButton(onClick = create, modifier = Modifier.size(40.dp), enabled = actionable) {
            Icon(Icons.Rounded.Add, "Новый чат в проекте ${first.projectName}", Modifier.size(17.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
internal fun ShowAllRow(first: ChatSummary, remaining: Int, open: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth()
            .padding(start = 26.dp, end = 10.dp).clip(RowShape)
            .clickable(role = Role.Button, onClick = open).heightIn(min = 40.dp)
            .padding(start = 10.dp, end = 12.dp).testTag("drawer-show-all-${first.groupKey}"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("Показать больше · $remaining", style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant, modifier = Modifier.weight(1f))
    }
}

@Composable
internal fun SessionCell(chat: ChatSummary, current: Boolean, group: ChatSummary?, showing: Boolean, select: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val settings = LocalAppSettings.current
    val active = chat.pending > 0 || chat.running
    Row(
        Modifier.fillMaxWidth()
            .padding(horizontal = 8.dp, vertical = 1.dp)
            .clip(RowShape).background(if (current) colors.surfaceContainerHigh else Color.Transparent)
            .clickable(role = Role.Button, onClick = select)
            .semantics {
                selected = current
                if (group == null) contentDescription = "${chat.displayTitle}, ${chat.projectName}"
                if (chat.pending > 0) stateDescription = "Ждёт ответа: ${chat.pending}"
                else if (chat.running) stateDescription = "В работе"
            }
            .heightIn(min = 34.dp).padding(start = if (group == null) 8.dp else 30.dp, end = 9.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(7.dp),
    ) {
        if (group == null && settings.showProjectIcons) ProjectFolder(chat, false)
        Text(
            chat.displayTitle, Modifier.weight(1f), style = OpenCodeTextStyles.subheadline,
            maxLines = 1, overflow = TextOverflow.Ellipsis,
            color = colors.onSurface.copy(alpha = if (current || active || settings.highContrast) 1f else 0.86f),
        )
        when {
            chat.pending > 0 -> Icon(Icons.Rounded.Notifications, null, Modifier.size(17.dp), tint = AttentionColor)
            chat.running -> ActivityRing(showing, settings.highContrast)
            group == null && chat.updated > 0 -> Text(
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

// Same path-derived hue, HSL and contrast target as Desktop project_ink.
@Composable
internal fun projectTint(chat: ChatSummary): Color {
    val colors = MaterialTheme.colorScheme
    val hue = chat.hue ?: return colors.onSurfaceVariant
    val background = colors.surfaceContainerLow
    return remember(hue, colors) {
        val base = Color.hsl(hue.coerceIn(0, 359).toFloat(), .65f, if (background.luminance() < .5f) .68f else .40f)
        fun contrast(color: Color, surface: Color): Float {
            val a = color.luminance() + .05f
            val b = surface.luminance() + .05f
            return maxOf(a, b) / minOf(a, b)
        }
        (0..10).asSequence().map { lerp(base, colors.onSurface, it / 10f) }
            .firstOrNull { contrast(it, background) >= 4.5f && contrast(it, colors.surfaceContainerHigh) >= 4.5f }
            ?: colors.onSurface
    }
}

@Composable
internal fun ProjectFolder(chat: ChatSummary, collapsed: Boolean) {
    Icon(
        painterResource(if (collapsed) R.drawable.ic_folder_closed else R.drawable.ic_folder),
        contentDescription = null, modifier = Modifier.size(16.dp), tint = projectTint(chat),
    )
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
