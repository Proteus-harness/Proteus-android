package dev.proteus.remote

import android.content.ClipData
import android.content.ClipboardManager
import android.widget.Toast
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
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
                    }
                }
            }
        }
    }
}

@Composable
private fun Paragraph(block: MarkdownBlock.Prose, streaming: Boolean) {
    val colors = MaterialTheme.colorScheme
    val type = MaterialTheme.typography
    val text = remember(block.content, colors) {
        buildAnnotatedString {
            append(block.content.text)
            for (span in block.content.spans) {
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
    MarkdownBody(
        text, style.copy(textIndent = indent), streaming, modifier,
        muted = block.quote > 0,
    )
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
        shape = RoundedCornerShape(15.dp),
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
                    CopyCode(source)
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
private fun CopyCode(source: String) {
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
                clipboard.setPrimaryClip(ClipData.newPlainText("Код", source))
                copied = true
            } catch (_: RuntimeException) {
                Toast.makeText(context, "Не удалось скопировать код", Toast.LENGTH_SHORT).show()
            }
        },
        enabled = source.isNotEmpty(),
        modifier = Modifier.size(34.dp),
    ) {
        if (copied) Icon(Icons.Rounded.Check, "Скопировано", Modifier.size(16.dp), tint = MaterialTheme.colorScheme.tertiary)
        else Icon(painterResource(R.drawable.ic_clipboard), "Копировать код", Modifier.size(16.dp),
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
        if (pages.size > 1) DisableSelection {
            Row(
                Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                TextButton({ selected = page - 1 }, enabled = page > 0) { Text("Назад") }
                Text("Часть " + (page + 1) + " из " + pages.size, style = MaterialTheme.typography.labelMedium)
                TextButton(
                    { selected = if (streaming && page + 1 == pages.lastIndex) -1 else page + 1 },
                    enabled = page < pages.lastIndex,
                ) { Text("Далее") }
            }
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
