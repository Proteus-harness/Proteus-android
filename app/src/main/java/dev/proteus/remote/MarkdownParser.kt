package dev.proteus.remote

// This is a text-only subset. No HTML parser, URL actions, remote resources,
// commands or embedded language renderers are involved.
internal enum class Mark { BOLD, ITALIC, STRIKE, CODE, LINK, ADDRESS }
internal data class MarkdownSpan(val start: Int, val end: Int, val mark: Mark)
internal data class MarkdownText(val text: String, val spans: List<MarkdownSpan> = emptyList())

internal sealed class MarkdownBlock(val start: Int, val end: Int) {
    class Prose(
        start: Int, end: Int, val content: MarkdownText, val heading: Int = 0, val quote: Int = 0,
        val bullet: String = "", val indent: Int = 0, val checked: Boolean? = null,
    ) : MarkdownBlock(start, end)

    class Table(
        start: Int, end: Int, val alignment: List<ColumnAlign>, val header: List<MarkdownText>,
        val rows: List<List<MarkdownText>>, val spanCount: Int,
    ) : MarkdownBlock(start, end) {
        val cellCount = (rows.size + 1) * header.size
        val rowsPerPage = minOf(24, 72 / header.size)
    }

    class Code(start: Int, end: Int, val language: String, val source: String, val closed: Boolean) :
        MarkdownBlock(start, end)
    class Rule(start: Int, end: Int) : MarkdownBlock(start, end)
}

internal enum class ColumnAlign { START, CENTER, END }
private const val MAX_CELLS = 768
private const val MAX_COLUMNS = 16
private const val MAX_BLOCKS = 144
private const val MAX_SPANS = 768
private const val WINDOW = 96 * 1024
private val breaks = charArrayOf('\n', '\r')
private val space = charArrayOf(' ', '\t')

// One instance per visible reply. A full replacement, including a sliding
// window at the start of a message, cannot reuse unrelated offsets.
internal class MarkdownParser {
    private var previous = ""
    private var blocks: List<MarkdownBlock> = emptyList()

    fun parse(raw: String): List<MarkdownBlock> {
        // Desktop already bounds the whole UTF-8 transcript. Apply a second
        // limit to UTF-16 units in case a peer exceeds its advertised window.
        val source = if (raw.length <= WINDOW) raw else {
            val start = raw.length - WINDOW
            "…\n" + raw.substring(if (raw[start].isLowSurrogate()) start + 1 else start)
        }
        if (source == previous) return blocks
        val result = ArrayList<MarkdownBlock>()
        if (blocks.isNotEmpty() && source.startsWith(previous)) {
            // The last structural line can turn back into prose on the next
            // chunk and join the preceding paragraph. A closed code block
            // is stable only after the newline following the closing marker.
            val last = blocks.last()
            val keep = when {
                last is MarkdownBlock.Code && last.closed && previous[last.end - 1] == '\n' -> blocks.size
                blocks.size == 1 -> 0
                // A partial delimiter can still invalidate the table and
                // return its header to the previous paragraph.
                last is MarkdownBlock.Table && last.rows.isEmpty() &&
                    previous[last.end - 1] !in breaks -> blocks.lastIndex - 1
                last.start > blocks[blocks.lastIndex - 1].end ||
                    previous.indexOf('\n', last.start) >= 0 -> blocks.lastIndex
                else -> blocks.lastIndex - 1
            }
            result.addAll(blocks.subList(0, keep))
        }
        var offset = result.lastOrNull()?.end ?: 0
        var cells = MAX_CELLS - result.sumOf { (it as? MarkdownBlock.Table)?.cellCount ?: 0 }
        var remaining = MAX_SPANS - result.sumOf {
            when (it) {
                is MarkdownBlock.Table -> it.spanCount
                is MarkdownBlock.Prose -> it.content.spans.size
                else -> 0
            }
        }
        while (offset < source.length) {
            val start = offset
            val end = source.lineEnd(start)
            val after = source.afterLine(end)
            if (end == start) {
                offset = after
                continue
            }
            val line = source.substring(start, end)
            if (line.isBlank()) {
                offset = after
                continue
            }
            // Unusually dense input remains selectable without building an
            // unbounded number of Text nodes or shaping thousands of spans.
            if (result.size == MAX_BLOCKS - 1 || remaining == 0) {
                result += MarkdownBlock.Prose(start, source.length, MarkdownText(source.substring(start)))
                break
            }
            val fence = line.fence()
            if (fence != null) {
                offset = after
                var codeEnd = source.length
                while (offset < source.length) {
                    val lineEnd = source.lineEnd(offset)
                    if (fence.closes(source, offset, lineEnd)) {
                        codeEnd = offset
                        offset = source.afterLine(lineEnd)
                        break
                    }
                    offset = source.afterLine(lineEnd)
                }
                result += MarkdownBlock.Code(start, offset, fence.language, source.substring(after, codeEnd), codeEnd < source.length)
                continue
            }
            offset = after
            val prefix = line.prefix()
            if (prefix.rule) {
                result += MarkdownBlock.Rule(start, after)
                continue
            }
            if (cells > 0 && prefix.plain) {
                val table = source.tableHeader(line, after, cells)
                if (table != null) {
                    val budget = remaining
                    fun styled(row: List<String>) = row.map { cell ->
                        Inline(cell, remaining).parse().also { remaining -= it.spans.size }
                    }
                    val header = styled(table.cells)
                    cells -= header.size
                    offset = table.after
                    val rows = mutableListOf<List<MarkdownText>>()
                    while (offset < source.length && cells >= header.size) {
                        val rowEnd = source.lineEnd(offset)
                        val row = source.substring(offset, rowEnd)
                        if (!row.prefix().plain || row.fence() != null) break
                        val values = row.cells() ?: break
                        if (values.size > header.size) break // Never discard overflow text.
                        rows += styled(List(header.size) { values.getOrElse(it) { "" } })
                        cells -= header.size
                        offset = source.afterLine(rowEnd)
                    }
                    result += MarkdownBlock.Table(start, offset, table.alignment, header, rows, budget - remaining)
                    continue
                }
            }
            val body = StringBuilder(if (prefix.checked == null) prefix.bullet else "").append(line, prefix.from, line.length)
            var heading = prefix.heading
            if (heading > 0) {
                val last = body.indexOfLast { it != ' ' && it != '\t' }
                var hashes = last
                while (hashes >= 0 && body[hashes] == '#') hashes--
                if (hashes < last && hashes >= 0 && body[hashes].isWhitespace()) {
                    body.setLength(hashes)
                }
            } else {
                // Keep paragraph lines together, including a wrapped list item
                // or adjacent quotes, but leave structural lines to the outer loop.
                while (offset < source.length) {
                    val nextEnd = source.lineEnd(offset)
                    if (nextEnd == offset) break
                    val next = source.substring(offset, nextEnd)
                    if (next.isBlank() || next.fence() != null) break
                    if (prefix.bullet.isEmpty() && prefix.quote == 0 && next.first() in "=-") {
                        val underline = next.trimEnd(' ', '\t')
                        if (underline.all { it == underline.first() }) {
                            heading = if (underline.first() == '=') 1 else 2
                            offset = source.afterLine(nextEnd)
                            break
                        }
                    }
                    val nextPrefix = next.prefix()
                    if (nextPrefix.rule || nextPrefix.heading > 0 || nextPrefix.bullet.isNotEmpty()
                        || nextPrefix.quote != prefix.quote
                    ) break
                    if (cells > 0 && nextPrefix.plain &&
                        source.tableHeader(next, source.afterLine(nextEnd), cells) != null
                    ) break
                    body.append('\n').append(next, nextPrefix.from, next.length)
                    offset = source.afterLine(nextEnd)
                }
            }
            val text = Inline(body.toString(), remaining).parse()
            result += MarkdownBlock.Prose(
                start, offset, text, heading, prefix.quote, prefix.bullet, prefix.indent, prefix.checked,
            )
            remaining -= text.spans.size
        }
        previous = source
        blocks = result
        return result
    }
}

private data class TableHeader(val cells: List<String>, val alignment: List<ColumnAlign>, val after: Int)

private fun String.tableHeader(line: String, after: Int, capacity: Int): TableHeader? {
    if ('|' !in line || after == length) return null
    val end = lineEnd(after)
    val separator = substring(after, end).cells() ?: return null
    if (separator.size > capacity) return null
    val alignment = separator.map { cell ->
        val dashes = cell.removePrefix(":").removeSuffix(":")
        if (dashes.isEmpty() || dashes.any { it != '-' }) return null
        when {
            !cell.endsWith(':') -> ColumnAlign.START
            cell.startsWith(':') -> ColumnAlign.CENTER
            else -> ColumnAlign.END
        }
    }
    val header = line.cells() ?: return null
    if (header.size != alignment.size) return null
    return TableHeader(header, alignment, afterLine(end))
}

// GFM requires pipes inside code spans to be escaped too. Remove just
// that escape before inline parsing, preserving literal pairs of slashes.
private fun String.cells(): List<String>? {
    if ('|' !in this) return null
    val line = trim()
    val cells = mutableListOf<String>()
    var i = if (line.startsWith('|')) 1 else 0
    var start = i
    val cell = StringBuilder()
    while (i < line.length) {
        if (cells.size >= MAX_COLUMNS || i - start >= 2048) return null
        val c = line[i++]
        when {
            c == '|' -> {
                cells += cell.toString().trim()
                cell.clear()
                start = i
            }
            c == '\\' && i < line.length -> {
                if (line[i] != '|') cell.append(c)
                cell.append(line[i++])
            }
            else -> cell.append(c)
        }
    }
    if (start == 0) return null
    if (start < i) cells += cell.toString().trim()
    return cells.takeIf { it.isNotEmpty() }
}

private fun String.lineEnd(start: Int): Int = indexOfAny(breaks, start).let { if (it < 0) length else it }

private fun String.afterLine(end: Int): Int = when {
    end == length -> end
    this[end] == '\r' && getOrNull(end + 1) == '\n' -> end + 2
    else -> end + 1
}

private fun String.runEnd(at: Int, stop: Int = length): Int {
    var i = at + 1
    while (i < stop && this[i] == this[at]) i++
    return i
}

private data class Fence(val marker: Char, val width: Int, val language: String) {
    fun closes(source: String, start: Int, end: Int): Boolean {
        var i = start
        while (i < end && source[i] == ' ') i++
        if (i - start > 3 || i == end || source[i] != marker) return false
        val close = source.runEnd(i, end)
        if (close - i < width) return false
        i = close
        while (i < end && source[i] in space) i++
        return i == end
    }
}

private fun String.fence(): Fence? {
    val first = indexOfFirst { it != ' ' }
    if (first !in 0..3 || this[first] !in "`~") return null
    val end = runEnd(first)
    if (end - first < 3 || this[first] == '`' && indexOf('`', end) >= 0) return null
    val language = substring(end).trimStart().take(32)
        .takeWhile { it.isLetterOrDigit() || it in "-_+#." }
    return Fence(this[first], end - first, language)
}

private data class Prefix(
    val from: Int, val quote: Int = 0, val heading: Int = 0, val bullet: String = "",
    val indent: Int = 0, val rule: Boolean = false, val checked: Boolean? = null,
) {
    val plain get() = !rule && heading == 0 && quote == 0 && bullet.isEmpty()
}

private fun String.prefix(): Prefix {
    var i = 0
    while (i < length && this[i] in space) i++
    var quote = 0
    while (getOrNull(i) == '>' && quote < 3) {
        quote++
        i++
        while (i < length && this[i] in space) i++
    }
    val base = if (quote > 0) i else 0
    if (i >= length) return Prefix(base, quote)
    val start = i
    val marker = this[i]
    if (marker == '#') {
        i = runEnd(i)
        if (i - start <= 6 && i < length && this[i] in space) {
            return Prefix(i + 1, quote, heading = i - start)
        }
        return Prefix(base, quote)
    }
    if (quote == 0 && marker in "-_*" && length - start >= 3
        && all { it == marker || it in space } && count { it == marker } >= 3
    ) return Prefix(0, rule = true)
    val bullet = when (marker) {
        '*', '-', '+' -> {
            i++
            "• "
        }
        in '0'..'9' -> {
            while (i < length && this[i] in '0'..'9' && i - start < 9) i++
            if (i == length || this[i] !in ".)") return Prefix(base, quote)
            substring(start, ++i) + " "
        }
        else -> return Prefix(base, quote)
    }
    if (i == length || this[i] !in space) return Prefix(base, quote)
    while (i < length && this[i] in space) i++
    val checked = if (getOrNull(i) == '[' && getOrNull(i + 2) == ']' &&
        (i + 3 == length || this[i + 3] in space)
    ) when (this[i + 1]) {
        'x', 'X' -> true
        ' ' -> false
        else -> null
    } else null
    if (checked != null) {
        i += 3
        while (i < length && this[i] in space) i++
    }
    return Prefix(i, quote, bullet = bullet, indent = if (quote > 0) 0 else (start / 2).coerceAtMost(4),
        checked = checked)
}

// Bound both lookahead and nesting. A forest of unmatched openers is linear
// in the size of the reply, and retains its literal text when the budget ends.
private class Inline(private val source: String, private val limit: Int) {
    private val output = StringBuilder(source.length)
    private val spans = ArrayList<MarkdownSpan>()
    private var budget = source.length * 8 + 32

    fun parse(): MarkdownText {
        write(0, source.length, 0)
        return MarkdownText(output.toString(), spans)
    }

    private fun span(start: Int, mark: Mark) {
        if (output.length > start && spans.size < limit) spans += MarkdownSpan(start, output.length, mark)
    }

    private fun write(from: Int, until: Int, depth: Int) {
        var i = from
        while (i < until) {
            if (depth > 6 || budget <= 0 || spans.size >= limit) {
                output.append(source, i, until)
                return
            }
            val marker = source[i]
            when {
                marker == '<' -> {
                    var end = i + 1
                    while (end < until && end - i <= 2048 && budget-- > 0 &&
                        source[end] != '>' && source[end] != '<' && source[end] != '\n'
                    ) end++
                    if (end < until && source[end] == '>') {
                        val inner = source.substring(i + 1, end)
                        if (inner.lowercase() in listOf("br", "br/", "br /")) {
                            output.append('\n')
                            i = end + 1
                            continue
                        }
                        if ((inner.startsWith("https://", true) || inner.startsWith("http://", true)) &&
                            inner.none { it.isWhitespace() }
                        ) {
                            val start = output.length
                            output.append(inner)
                            span(start, Mark.LINK)
                            i = end + 1
                            continue
                        }
                    }
                    output.append(source[i++])
                }
                marker == '\\' && i + 1 < until &&
                    (source[i + 1] == '\n' || source[i + 1] in '!'..'~' && !source[i + 1].isLetterOrDigit()) -> {
                    output.append(source[i + 1])
                    i += 2
                }
                marker == '[' || marker == '!' && source.getOrNull(i + 1) == '[' -> {
                    val end = link(i, until, depth)
                    if (end > i) i = end else output.append(source[i++])
                }
                marker in "`*_~" -> {
                    val after = source.runEnd(i, until)
                    val width = after - i
                    val code = marker == '`'
                    val eligible = code || (width <= 3 && (marker != '~' || width == 2)
                        && after < until && !source[after].isWhitespace()
                        && !(marker == '_' && i > from && source[i - 1].isLetterOrDigit()))
                    val end = if (eligible) close(after, until, marker, width) else -1
                    if (end <= after) {
                        output.append(source, i, after)
                        i = after
                        continue
                    }
                    val start = output.length
                    if (code) {
                        val literal = source.substring(after, end).replace('\n', ' ')
                        if (literal.startsWith(' ') && literal.endsWith(' ') && literal.isNotBlank()) {
                            output.append(literal, 1, literal.lastIndex)
                        } else output.append(literal)
                        span(start, Mark.CODE)
                    } else {
                        write(after, end, depth + 1)
                        if (marker == '~') span(start, Mark.STRIKE)
                        else {
                            if (width >= 2) span(start, Mark.BOLD)
                            if (width != 2) span(start, Mark.ITALIC)
                        }
                    }
                    i = end + width
                }
                else -> output.append(source[i++])
            }
        }
    }

    private fun close(start: Int, until: Int, marker: Char, width: Int): Int {
        var i = start
        while (i < until && budget-- > 0) {
            val ch = source[i]
            if (marker != '`' && ch == '\\') {
                i += 2
            } else if (ch == marker) {
                val after = source.runEnd(i, until)
                val n = after - i
                budget -= n - 1
                if (marker == '`') {
                    if (n == width) return i
                } else if ((n == width || n == 3 && width < 3 && marker != '~')
                    && !source[i - 1].isWhitespace()
                    && !(marker == '_' && after < until && source[after].isLetterOrDigit())
                ) return after - width
                i = after
            } else if (ch == '`') {
                val after = source.runEnd(i, until)
                val end = close(after, until, ch, after - i)
                i = if (end == -1) after else end + (after - i)
            } else i++
        }
        return -1
    }

    private fun link(at: Int, until: Int, depth: Int): Int {
        val image = source[at] == '!'
        val label = at + if (image) 2 else 1
        val end = paired(label, until, '[', ']')
        if (end < 0 || end + 1 >= until || source[end + 1] != '(') return -1
        val close = paired(end + 2, until, '(', ')')
        if (close < 0) return -1
        val address = source.substring(end + 2, close).trim().removeSurrounding("<", ">")
        if (address.isEmpty()) return -1
        val start = output.length
        if (image) output.append("Изображение · ")
        write(label, end, depth + 1)
        val titled = output.length > start
        if (titled) {
            span(start, Mark.LINK)
            output.append(" (")
        }
        val addressStart = output.length
        output.append(address)
        span(addressStart, if (titled) Mark.ADDRESS else Mark.LINK)
        if (titled) output.append(')')
        return close + 1
    }

    private fun paired(start: Int, until: Int, open: Char, close: Char): Int {
        var level = 1
        var i = start
        while (i < until && budget-- > 0) {
            when (source[i]) {
                '\n' -> return -1
                '\\' -> i++
                open -> level++
                close -> if (--level == 0) return i
            }
            i++
        }
        return -1
    }
}

// Return only start positions. No duplicate copies of a large code block.
// Prefer a recent line break and never split a surrogate pair or CRLF.
internal fun markdownPages(text: String): List<Int> = buildList {
    add(0)
    var lineStart = 0
    var lines = 0
    var i = 0
    while (i < text.length) {
        val c = text[i++]
        if (c == '\n' || c == '\r') {
            if (c == '\r' && text.getOrNull(i) == '\n') i++
            lineStart = i
            lines++
        } else if (c.isHighSurrogate() && text.getOrNull(i)?.isLowSurrogate() == true) i++
        if (i < text.length && (lines >= 256 || i - last() >= 24 * 1024)) {
            add(if (lineStart - last() >= 12 * 1024) lineStart else i)
            lines = 0
        }
    }
}

internal data class CodeLine(val offset: Int, val label: String)

// Same unnumbered text fences as Desktop. Count logical lines across
// pages, including CRLF and a page that starts midway through a line.
internal fun codeGutter(language: String, source: String, start: Int, length: Int): List<CodeLine> {
    when (language.trim().lowercase()) {
        "", "md", "markdown", "text", "plaintext", "txt", "text/plain", "text/markdown" -> return emptyList()
    }
    val lines = mutableListOf<CodeLine>()
    var number = 1
    for (i in 0 until start + length) {
        if (i == 0 || source[i - 1] == '\n' || (source[i - 1] == '\r' && source[i] != '\n')) {
            if (i >= start) lines.add(CodeLine(i - start, number.toString()))
            number++
        }
    }
    return lines
}
