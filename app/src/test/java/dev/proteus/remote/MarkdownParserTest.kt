package dev.proteus.remote

import org.junit.Assert.*
import org.junit.Test

class MarkdownParserTest {
    @Test fun codeNumbersFollowSourceLinesAndSkipPlainFences() {
        val code = "a\r\n\nbb\nc"
        assertEquals(listOf(CodeLine(0, "1"), CodeLine(3, "2"), CodeLine(4, "3"), CodeLine(7, "4")),
            codeGutter("sh", code, 0, code.length))
        assertEquals(listOf(CodeLine(0, "3"), CodeLine(3, "4")), codeGutter("rs", code, 4, 4))
        assertEquals(listOf(CodeLine(2, "4")), codeGutter("kotlin", code, 5, 3))
        for (plain in listOf("", "md", "TEXT", "text/markdown", "txt", "plaintext")) {
            assertTrue(codeGutter(plain, code, 0, code.length).isEmpty())
        }
    }

    private fun prose(source: String) = (MarkdownParser().parse(source).single() as MarkdownBlock.Prose).content
    private fun MarkdownText.parts(mark: Mark) =
        spans.filter { it.mark == mark }.map { text.substring(it.start, it.end) }

    @Test fun tablesAlignAndKeepInlineFormattingAndEscapedPipes() {
        val source = "Итог\n**Название** | Вид | Баллы\r\n:-- | :-: | --:\r\n" +
            "| `x\\|y` | *тип* | 10 |\n| A\\|B | ~~старое~~ |\n\nПосле"
        val blocks = MarkdownParser().parse(source)
        assertEquals(3, blocks.size)
        val table = blocks[1] as MarkdownBlock.Table
        assertEquals(listOf(ColumnAlign.START, ColumnAlign.CENTER, ColumnAlign.END), table.alignment)
        assertEquals(listOf("Название"), table.header.first().parts(Mark.BOLD))
        assertEquals(listOf("x|y"), table.rows.first()[0].parts(Mark.CODE))
        assertEquals(listOf("тип"), table.rows.first()[1].parts(Mark.ITALIC))
        assertEquals(listOf("A|B", "старое", ""), table.rows.last().map { it.text })
        assertEquals(listOf("старое"), table.rows.last()[1].parts(Mark.STRIKE))
        assertEquals("После", (blocks.last() as MarkdownBlock.Prose).content.text)
    }

    @Test fun tablesStayBoundedAndDoNotDropTextWhenMalformedOrInsideCode() {
        val invalid = "A | B\n--- | --- | ---\n1 | 2"
        assertEquals(invalid, prose(invalid).text)
        val valid = "A | B\n--- | ---\n"
        val code = MarkdownParser().parse("```md\n$valid```").single() as MarkdownBlock.Code
        assertEquals(valid, code.source)
        val blocks = MarkdownParser().parse(valid + "a | b\n".repeat(1800) + "конец")
        val table = blocks.first() as MarkdownBlock.Table
        assertTrue(table.cellCount <= 768)
        assertTrue(table.rows.size > table.rowsPerPage)
        assertTrue((blocks.last() as MarkdownBlock.Prose).content.text.endsWith("конец"))
    }

    @Test fun tasksAndInlineBreaksAreReadableAndInert() {
        val source = "- [x] **дело**\n  * [ ] `проверка`\n1. [X] готово\n- [n] как есть"
        val body = MarkdownParser().parse(source).filterIsInstance<MarkdownBlock.Prose>()
        assertEquals(listOf(true, false, true, null), body.map { it.checked })
        assertEquals(listOf("дело", "проверка", "готово", "• [n] как есть"), body.map { it.content.text })
        assertEquals(1, body[1].indent)
        assertEquals("1. ", body[2].bullet)
        assertEquals(listOf("проверка"), body[1].content.parts(Mark.CODE))
        val links = prose("<https://example.invalid/a_b_c><br />`<br>`\\\nконец")
        assertEquals("https://example.invalid/a_b_c\n<br>\nконец", links.text)
        assertEquals(listOf("https://example.invalid/a_b_c"), links.parts(Mark.LINK))
    }

    @Test fun tableAndTaskStreamingMatchesFreshAtEveryOffset() {
        val input = "Перед\n| a | b |\n| :- | --: |\n| x | **y** |\n1 | 2\n- [x] Готово\n\n" +
            "Текст\na | b\n- | - сломано\n"
        val parser = MarkdownParser()
        for (end in input.indices) {
            val part = input.take(end)
            assertEquals("at $part", signature(MarkdownParser().parse(part)), signature(parser.parse(part)))
        }
    }

    @Test fun emphasisUsesUtf16OffsetsAndLeavesCodeOpaque() {
        val content = prose("✨ **важно _тут_** и ***оба***, ~~старое~~. `**текст**`, ``x ` y``.")
        assertEquals("✨ важно тут и оба, старое. **текст**, x ` y.", content.text)
        assertEquals(listOf("важно тут", "оба"), content.parts(Mark.BOLD))
        assertEquals(listOf("тут", "оба"), content.parts(Mark.ITALIC))
        assertEquals(listOf("старое"), content.parts(Mark.STRIKE))
        assertEquals(listOf("**текст**", "x ` y"), content.parts(Mark.CODE))
        val nested = prose("**один `**` два**")
        assertEquals(listOf("один ** два"), nested.parts(Mark.BOLD))
        assertEquals(listOf("**"), nested.parts(Mark.CODE))
    }

    @Test fun escapedAndIncompleteDelimitersStayReadable() {
        for (literal in listOf("value_in_code", "2 * 3 * 4", "`ещё", "**без конца", "[без адреса](", "a ~~ b")) {
            assertEquals(MarkdownText(literal), prose(literal))
        }
        assertEquals(MarkdownText("*текст* _x_ `a`"), prose("\\*текст\\* \\_x\\_ \\`a\\`"))
        assertEquals("в пути", prose("**в пути**").text)
    }

    @Test fun recognizesHeadingsListsRulesAndQuotesWithoutChangingTheNumbers() {
        val text = "# Заголовок ###\n\n## Раздел\n- Пункт\n  + **Подпункт**\n52. Номер\n7) Другой\n" +
            "> `слово`\n> продолжение\n>> Внутри\n\n---\n\nКонец"
        val blocks = MarkdownParser().parse(text)
        val body = blocks.filterIsInstance<MarkdownBlock.Prose>()
        assertEquals(listOf(1, 2), body.take(2).map { it.heading })
        assertEquals("Заголовок", body[0].content.text)
        assertEquals(listOf("• Пункт", "• Подпункт", "52. Номер", "7) Другой"), body.subList(2, 6).map { it.content.text })
        assertEquals(1, body[3].indent)
        assertEquals(listOf("Подпункт"), body[3].content.parts(Mark.BOLD))
        assertEquals(1, body[6].quote)
        assertEquals("слово\nпродолжение", body[6].content.text)
        assertEquals(2, body[7].quote)
        assertTrue(blocks[8] is MarkdownBlock.Rule)
        assertEquals("Конец", body.last().content.text)
    }

    @Test fun linksAndImageSourcesRemainVisibleAndInert() {
        val source = "[**Сайт**](https://example.invalid/test_(a)) ![схема](file:///x) [другое](custom:example)"
        val content = prose(source)
        assertEquals(
            "Сайт (https://example.invalid/test_(a)) Изображение · схема (file:///x) другое (custom:example)",
            content.text,
        )
        assertEquals(listOf("https://example.invalid/test_(a)", "file:///x", "custom:example"), content.parts(Mark.ADDRESS))
        assertEquals(listOf("Сайт"), content.parts(Mark.BOLD))
        assertEquals("https://example.invalid", prose("[](https://example.invalid)").text)
        val html = "<img src=\"https://example.invalid/pixel\">"
        assertEquals(MarkdownText(html), prose(html))
        assertEquals("[сырьё](x)", prose("`[сырьё](x)`").text)
    }

    @Test fun closedAndStreamingCodeRetainTheExactClipboardPayload() {
        val parser = MarkdownParser()
        val code = "\t#a  \r\n```\r\n**текст**\r\n    ````\r\n~~~\r\n"
        val opening = "````kotlin extras\r\n"
        val pending = parser.parse(opening + code).single() as MarkdownBlock.Code
        assertEquals("kotlin", pending.language)
        assertEquals(code, pending.source)
        val closed = parser.parse(opening + code + "  ````` \t\r\n\n**Готово**")
        assertEquals(2, closed.size)
        assertEquals(code, (closed.first() as MarkdownBlock.Code).source)
        assertEquals("Готово", (closed.last() as MarkdownBlock.Prose).content.text)
        assertEquals("abc", (parser.parse("~~~sh\nabc").single() as MarkdownBlock.Code).source)
        assertEquals("", (parser.parse("```\n```").single() as MarkdownBlock.Code).source)
        assertEquals("без конца", (parser.parse("```py\nбез конца").single() as MarkdownBlock.Code).source)
    }

    @Test fun warmParserMatchesFreshParsingAtEveryBoundaryAndAfterARollingWindow() {
        val parser = MarkdownParser()
        val input = "# Версия\r\n\r\n> **Изменения**\n- *один*\n- два\n\nЕщё\n---продолжение\n" +
            "```kotlin\r\nval x = \"🪶\"\r\n```\n\n[Тест](https://example.invalid/a(b))\n\n```\n\n```ещё\n```\n"
        for (end in 0..input.length) {
            val part = input.take(end)
            assertEquals("at offset $end", signature(MarkdownParser().parse(part)), signature(parser.parse(part)))
        }
        val first = parser.parse(input)
        assertSame(first, parser.parse(input))
        val appended = parser.parse(input + "Конец")
        assertSame(first.first(), appended.first())
        val replacement = input.drop(7) + "Конец!"
        assertEquals(signature(MarkdownParser().parse(replacement)), signature(parser.parse(replacement)))
        assertTrue(parser.parse("").isEmpty())
    }

    @Test fun appendingAfterCompleteFenceReusesItsBodyAndCanInvalidateAHeading() {
        val parser = MarkdownParser()
        val fence = "~~~txt\n" + "abc".repeat(16000) + "\n~~~\n"
        val original = parser.parse(fence).single()
        val heading = parser.parse(fence + "Подчёркнутый заголовок\n===")
        assertSame(original, heading.first())
        assertEquals(1, (heading.last() as MarkdownBlock.Prose).heading)
        val corrected = parser.parse(fence + "Подчёркнутый заголовок\n===x")
        assertSame(original, corrected.first())
        assertEquals(0, (corrected.last() as MarkdownBlock.Prose).heading)
    }

    @Test fun arbitraryChunksAndMixedLineEndingsHaveIdenticalColdAndWarmResults() {
        val random = kotlin.random.Random(512)
        val pieces = listOf("a", " ", "# ", "\r", "\n", "\r\n", "> ", "---", "~~~", "-", "__", "[]", "(x)", "＊", "😀")
        repeat(50) {
            val parser = MarkdownParser()
            val body = StringBuilder()
            repeat(80) {
                body.append(pieces.random(random))
                val wire = body.toString()
                assertEquals(signature(MarkdownParser().parse(wire)), signature(parser.parse(wire)))
            }
        }
    }

    private fun signature(blocks: List<MarkdownBlock>) = blocks.map { block ->
        val change = when (block) {
            is MarkdownBlock.Code -> listOf(block.language, block.source, block.closed)
            is MarkdownBlock.Prose -> listOf(block.content, block.heading, block.bullet, block.quote, block.indent, block.checked)
            is MarkdownBlock.Table -> listOf(block.header, block.rows, block.alignment, block.spanCount)
            is MarkdownBlock.Rule -> "rule"
        }
        Triple(block.start, block.end, change)
    }

    @Test(timeout = 5000) fun denseAndMalformedInputHasBoundedBlocksAndStylesWithoutLosingItsTail() {
        val budget = 96 * 1024
        val malformed = "[".repeat(budget)
        assertEquals(MarkdownText(malformed), prose(malformed))
        val dense = "*a* ".repeat(budget / 4 - 1) + "end"
        val bounded = prose(dense)
        assertTrue(bounded.spans.size <= 768)
        assertTrue(bounded.text.endsWith("end"))
        assertEquals(budget / 4 - 1, bounded.text.count { it == 'a' })
        val rows = "# a\n".repeat(budget / 4 - 1) + "end"
        val blocks = MarkdownParser().parse(rows)
        assertTrue(blocks.size <= 144)
        assertEquals(rows.length, blocks.last().end)
        assertTrue((blocks.last() as MarkdownBlock.Prose).content.text.endsWith("end"))
    }

    @Test fun pagingPreservesBodyAndKeepsCrlfAndSurrogatesTogether() {
        val texts = listOf(
            "", "\r\n".repeat(12_000), "a".repeat(24 * 1024 - 1) + "🪶дальше",
            "a".repeat(24 * 1024 - 1) + "\r\nabc", "строка 🪶\r\n".repeat(5300),
        )
        for (text in texts) {
            val starts = markdownPages(text)
            assertEquals(0, starts.first())
            val pages = starts.mapIndexed { i, first ->
                text.substring(first, starts.getOrNull(i + 1) ?: text.length)
            }
            assertEquals(text, pages.joinToString(""))
            assertTrue(pages.all { it.length <= 24 * 1024 + 1 && it.count { ch -> ch == '\n' } <= 256 })
            assertTrue(pages.none { it.firstOrNull()?.isLowSurrogate() == true || it.lastOrNull()?.isHighSurrogate() == true })
            assertTrue(pages.none { it.endsWith("\r") })
        }
    }
}
