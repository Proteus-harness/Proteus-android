package dev.proteus.remote

import android.content.ClipData
import android.content.ClipboardManager
import android.widget.Toast
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.DisableSelection
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextIndent
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

@Composable
internal fun AssistantMarkdown(text: String, streaming: Boolean) {
    // The transcript retains a single item and anchor per reply. Offsets keep
    // the horizontal position of each fence when a later chunk arrives.
    val parser = remember { MarkdownParser() }
    val blocks = remember(text) { parser.parse(text) }
    if (blocks.isEmpty()) {
        Text(if (streaming) "…" else "", style = MaterialTheme.typography.bodyLarge)
        return
    }
    SelectionContainer {
        Column(Modifier.fillMaxWidth()) {
            blocks.forEachIndexed { index, block ->
                key(block.start) {
                    if (index > 0) {
                        val previous = blocks[index - 1]
                        val tight = previous.end == block.start && block is MarkdownBlock.Prose &&
                            previous is MarkdownBlock.Prose && previous.bullet.isNotEmpty() && block.bullet.isNotEmpty()
                        Spacer(Modifier.height(if (tight) 4.dp else 16.dp))
                    }
                    when (block) {
                        is MarkdownBlock.Rule -> HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                        is MarkdownBlock.Code -> CodeBlock(block, streaming)
                        is MarkdownBlock.Prose -> Paragraph(block, streaming)
                        is MarkdownBlock.Table -> MarkdownTable(block, streaming)
                    }
                }
            }
        }
    }
}

@Composable
private fun styledText(content: MarkdownText): AnnotatedString {
    val colors = MaterialTheme.colorScheme
    return remember(content, colors) {
        buildAnnotatedString {
            append(content.text)
            for (span in content.spans) {
                // Pure visual spans. Even image destinations are plain,
                // selectable strings with no click handler or URL annotation.
                val style = when (span.mark) {
                    Mark.BOLD -> SpanStyle(fontWeight = FontWeight.Bold)
                    Mark.ITALIC -> SpanStyle(fontStyle = FontStyle.Italic)
                    Mark.STRIKE -> SpanStyle(textDecoration = TextDecoration.LineThrough)
                    Mark.CODE -> SpanStyle(
                        fontFamily = OpenCodeFonts.monospace, fontSize = 0.92.em,
                        background = colors.surfaceContainerHigh, color = colors.onSurface,
                    )
                    Mark.LINK -> SpanStyle(color = colors.secondary, textDecoration = TextDecoration.Underline)
                    Mark.ADDRESS -> SpanStyle(color = colors.onSurfaceVariant, fontSize = 0.94.em)
                }
                addStyle(style, span.start, span.end)
            }
        }
    }
}

@Composable
private fun Paragraph(block: MarkdownBlock.Prose, streaming: Boolean) {
    val colors = MaterialTheme.colorScheme
    val type = MaterialTheme.typography
    val text = styledText(block.content)
    val style = when (block.heading) {
        0 -> type.bodyLarge.copy(lineHeight = 19.5.sp)
        1 -> type.titleLarge.copy(fontSize = 19.sp, lineHeight = 25.sp, fontWeight = FontWeight.Bold)
        2 -> type.titleMedium.copy(fontSize = 17.sp, lineHeight = 23.sp, fontWeight = FontWeight.Bold)
        else -> type.bodyLarge.copy(fontWeight = FontWeight.Bold)
    }
    val indent = if (block.bullet.isEmpty()) TextIndent.None
        else TextIndent(restLine = (block.bullet.length * 0.58f).em)
    val modifier = Modifier.fillMaxWidth().padding(start = (block.indent * 14).dp)
        .then(if (block.heading > 0) Modifier.semantics { heading() } else Modifier)
        .drawBehind {
            repeat(block.quote) { i ->
                val x = (1 + i * 9).dp.toPx()
                drawLine(colors.outline, Offset(x, 0f), Offset(x, size.height), strokeWidth = 2.dp.toPx())
            }
        }
        .padding(start = if (block.quote > 0) (block.quote * 9 + 4).dp else 0.dp)
    if (block.checked == null) {
        MarkdownBody(text, style.copy(textIndent = indent), streaming, modifier, muted = block.quote > 0)
    } else {
        Row(modifier, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (block.bullet.firstOrNull()?.isDigit() == true) {
                Text(block.bullet.trimEnd(), style = style, color = colors.onSurfaceVariant)
            }
            DisableSelection {
                val box = androidx.compose.foundation.shape.RoundedCornerShape(4.dp)
                Box(
                    Modifier.padding(top = 2.dp).size(16.dp)
                        .then(if (block.checked) Modifier.background(colors.secondary, box)
                        else Modifier.border(1.dp, colors.outline, box))
                        .semantics {
                            role = Role.Checkbox
                            toggleableState = ToggleableState(block.checked)
                            disabled()
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    if (block.checked) Icon(Icons.Rounded.Check, null, Modifier.size(14.dp), colors.onSecondary)
                }
            }
            MarkdownBody(text, style, streaming, Modifier.weight(1f), muted = block.checked || block.quote > 0)
        }
    }
}

@Composable
private fun CodeBlock(block: MarkdownBlock.Code, streaming: Boolean) {
    val colors = MaterialTheme.colorScheme
    val source = block.source
    val text = remember(source) {
        // The terminating line break belongs on the clipboard. Do not draw
        // another empty row for it inside the already padded code surface.
        AnnotatedString(source.removeSuffix("\n").removeSuffix("\r"))
    }
    Surface(
        modifier = Modifier.widthIn(min = 104.dp).width(IntrinsicSize.Max),
        shape = ProteusShape.card,
        color = colors.surfaceContainer,
        contentColor = colors.onSurface,
    ) {
        Column {
            DisableSelection {
                Row(
                    Modifier.fillMaxWidth().padding(start = 12.dp, end = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        block.language.ifBlank { "Код" }, Modifier.weight(1f),
                        style = MaterialTheme.typography.labelMedium, color = colors.onSurfaceVariant,
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                    CopyText(source, "Код", "Копировать код")
                }
            }
            MarkdownBody(
                text, MaterialTheme.typography.bodySmall.copy(fontFamily = OpenCodeFonts.monospace),
                streaming, Modifier.fillMaxWidth().padding(bottom = 10.dp), codeLanguage = block.language,
            )
        }
    }
}

@Composable
internal fun CopyText(source: String, name: String, description: String) {
    val context = LocalContext.current
    var copied by remember(source) { mutableStateOf(false) }
    if (copied) LaunchedEffect(Unit) {
        delay(1800)
        copied = false
    }
    IconButton(
        onClick = {
            try {
                val clipboard = checkNotNull(context.getSystemService(ClipboardManager::class.java))
                clipboard.setPrimaryClip(ClipData.newPlainText(name, source))
                copied = true
            } catch (_: RuntimeException) {
                Toast.makeText(context, "Не удалось скопировать текст", Toast.LENGTH_SHORT).show()
            }
        },
        enabled = source.isNotEmpty(),
        modifier = Modifier.size((34.dp * LocalAppSettings.current.widgetScale).coerceIn(34.dp, 48.dp)),
    ) {
        val size = Modifier.size(16.dp * LocalAppSettings.current.widgetScale)
        if (copied) Icon(Icons.Rounded.Check, "Скопировано", size, tint = MaterialTheme.colorScheme.tertiary)
        else Icon(painterResource(R.drawable.ic_clipboard), description, size,
            tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun MarkdownBody(
    text: AnnotatedString, style: TextStyle, streaming: Boolean, modifier: Modifier,
    codeLanguage: String? = null, muted: Boolean = false,
) {
    // Bound a single Android text layout even for thousands of hard breaks.
    // Each page remains accessible, and the code action copies all pages.
    val pages = remember(text.text) { markdownPages(text.text) }
    var selected by remember { mutableIntStateOf(if (streaming) -1 else 0) }
    val page = if (selected < 0) pages.lastIndex else selected.coerceAtMost(pages.lastIndex)
    val shown = remember(text, page) {
        if (pages.size == 1) text else text.subSequence(pages[page], pages.getOrNull(page + 1) ?: text.length)
    }
    Column(modifier) {
        if (codeLanguage != null) {
            val gutter = remember(text.text, page, codeLanguage) {
                codeGutter(codeLanguage, text.text, pages[page], shown.length)
            }
            CodePage(shown, style, gutter)
        } else {
            Text(
                shown, style = style,
                color = when {
                    muted -> MaterialTheme.colorScheme.onSurfaceVariant
                    LocalAppSettings.current.highContrast -> MaterialTheme.colorScheme.onSurface
                    else -> MaterialTheme.colorScheme.onSurface.copy(alpha = 0.92f)
                },
            )
        }
        PageControls(page, pages.size, streaming) { selected = it }
    }
}

@Composable
private fun PageControls(page: Int, count: Int, streaming: Boolean, select: (Int) -> Unit) {
    if (count <= 1) return
    DisableSelection {
        Row(
            Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            TextButton(shape = ProteusShape.control, onClick = { select(page - 1) }, enabled = page > 0) { Text("Назад") }
            Text("Часть ${page + 1} из $count", style = MaterialTheme.typography.labelMedium)
            TextButton(
                { select(if (streaming && page + 1 == count - 1) -1 else page + 1) },
                enabled = page < count - 1,
                shape = ProteusShape.control,
            ) { Text("Далее") }
        }
    }
}

@Composable
private fun MarkdownTable(block: MarkdownBlock.Table, streaming: Boolean) {
    val colors = MaterialTheme.colorScheme
    val perPage = block.rowsPerPage
    val count = maxOf(1, (block.rows.size + perPage - 1) / perPage)
    var selected by remember { mutableIntStateOf(if (streaming) -1 else 0) }
    val page = if (selected < 0) count - 1 else selected.coerceAtMost(count - 1)
    val first = page * perPage
    val rows = block.rows.subList(first, minOf(first + perPage, block.rows.size))
    // Size each column once across pages, including the header. A single
    // horizontal scroll keeps header and body aligned on narrow phones.
    val fontSize = MaterialTheme.typography.bodyMedium.fontSize
    val em = with(LocalDensity.current) { fontSize.toDp() }
    val widths = remember(block, em) {
        block.header.mapIndexed { index, head ->
            val length = maxOf(head.text.length, block.rows.maxOfOrNull { it[index].text.length } ?: 0)
            (em * (length * 0.68f) + 26.dp).coerceIn(96.dp, 272.dp)
        }
    }
    Surface(
        shape = ProteusShape.control, color = colors.surfaceContainer,
        border = BorderStroke(0.75.dp, colors.outlineVariant),
    ) {
        Column {
            Column(Modifier.horizontalScroll(rememberScrollState()).width(IntrinsicSize.Max)) {
                for (i in -1 until rows.size) {
                    val header = i == -1
                    val cells = if (header) block.header else rows[i]
                    if (!header) HorizontalDivider(color = colors.outlineVariant)
                    Row(Modifier.height(IntrinsicSize.Min)) {
                        cells.forEachIndexed { index, cell ->
                            if (index > 0) VerticalDivider(thickness = 0.75.dp, color = colors.outlineVariant)
                            Text(
                                styledText(cell), Modifier.width(widths[index]).padding(horizontal = 10.dp, vertical = 8.dp),
                                style = MaterialTheme.typography.bodyMedium,
                                color = if (header) colors.onSurfaceVariant else colors.onSurface,
                                fontWeight = if (header) FontWeight.SemiBold else FontWeight.Normal,
                                textAlign = when (block.alignment[index]) {
                                    ColumnAlign.START -> TextAlign.Start
                                    ColumnAlign.CENTER -> TextAlign.Center
                                    ColumnAlign.END -> TextAlign.End
                                },
                            )
                        }
                    }
                }
            }
            PageControls(page, count, streaming) { selected = it }
        }
    }
}

@Composable
private fun CodePage(text: AnnotatedString, style: TextStyle, gutter: List<CodeLine>) {
    val colors = MaterialTheme.colorScheme
    val density = LocalDensity.current
    val paint = remember(density, style, colors.onSurfaceVariant) {
        android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
            typeface = android.graphics.Typeface.MONOSPACE
            textSize = with(density) { style.fontSize.toPx() }
            color = colors.onSurfaceVariant.toArgb()
            textAlign = android.graphics.Paint.Align.RIGHT
        }
    }
    val inset = gutter.lastOrNull()?.let { with(density) { paint.measureText(it.label).toDp() } + 10.dp } ?: 0.dp
    var layout by remember(text) { mutableStateOf<TextLayoutResult?>(null) }
    // Draw in the margin so numbers never enter a selection. Use actual
    // baselines, including when Android wraps an exceptionally wide line.
    Text(
        text, style = style, color = colors.onSurface, onTextLayout = { layout = it },
        modifier = Modifier.padding(start = 12.dp).drawBehind {
            val result = layout ?: return@drawBehind
            for (line in gutter) {
                val y = result.getLineBaseline(result.getLineForOffset(line.offset))
                drawContext.canvas.nativeCanvas.drawText(line.label, inset.toPx() - 10.dp.toPx(), y, paint)
            }
        }.padding(start = inset).horizontalScroll(rememberScrollState())
            .widthIn(max = 2048.dp).padding(end = 12.dp),
    )
}
