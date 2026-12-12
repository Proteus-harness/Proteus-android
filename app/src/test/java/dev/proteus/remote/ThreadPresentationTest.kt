package dev.proteus.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ThreadPresentationTest {
    private val question = Question("city", "Город", "Куда поедем?", false, true, listOf(Choice("Казань", "")))
    private val input = Pending.Input("p", "Вопрос", listOf(question))
    private val approval = Pending.Approval(
        "a", "request_user_input",
        "command approval\n/test\n\n" +
            """{"questions":[{"header":"Город","id":"city","options":["Казань"],"question":"Куда поедем?"}]}""",
    )
    private fun message(i: Int) = Message("$i", "assistant", "Строка $i", false)

    @Test fun bottomAndReadingAnchorsSurviveSendStreamingAndTheSlidingWindow() {
        val old = List(100, ::message)
        val initial = transcriptRows(old)
        val bottom = initial.first().key
        val history = initial.first { it.message == old[45] }.key
        val sent = Message("100", "user", "Вопрос", false)
        val receiving = message(101).copy(streaming = true)
        val answered = receiving.copy(text = "Готово", streaming = false)
        val snapshots = listOf(
            old + sent,
            old + sent + receiving,
            old + sent + receiving.copy(text = "Много текста".repeat(200)),
            old + sent + answered,
        )
        for (messages in snapshots) {
            val rows = transcriptRows(messages.takeLast(100))
            assertNull(rows.first().message)
            assertEquals(bottom, rows.first().key)
            assertEquals(messages.last(), rows[1].message)
            assertEquals(old[45], rows.single { it.key == history }.message)
            assertEquals(messages.takeLast(100), rows.mapNotNull { it.message }.reversed())
        }
    }

    @Test fun repeatedAndOpaqueMessageIdsNeverCollideWithTheBottomOrTruncationNotice() {
        val messages = listOf("bottom", "bottom", "truncated", "0:bottom").map { message(1).copy(id = it) }
        val keys = transcriptRows(messages).map { it.key } + "truncated"
        assertEquals(keys.size, keys.distinct().size)
        assertEquals(transcriptRows(emptyList()).first().key, keys.first())
    }

    @Test fun approvalAndAnswerShareTheQuestionButKeepDifferentActions() {
        fun ui(request: Pending) = ClientState(
            thread = ChatState("chat", "", "run", emptyList(), listOf(request), false),
        )
        assertEquals(question.question, approval.preview())
        assertEquals(question.question, input.preview())
        assertEquals("Нужно разрешение", ui(approval).runLabel())
        assertEquals("Нужен ответ", ui(input).runLabel())
        assertEquals("Отправляем решение…", ui(approval).copy(sending = Action.APPROVE).runLabel())
        assertEquals("Отправляем ответ…", ui(input).copy(sending = Action.ANSWER).runLabel())
        assertEquals("Останавливаем…", ui(input).copy(cancelledRun = "run").runLabel())
        assertEquals("Город", input.heading())
        assertNull(question.visibleHeader(input.heading()))
        assertNull(question.copy(header = "Вопрос").visibleHeader("Вопросы от Proteus"))
        assertEquals("Город", question.visibleHeader("Маршрут"))
        assertEquals("Маршрут", input.copy(title = "Маршрут").heading())
        assertEquals("Вопросы от Proteus", input.copy(questions = listOf(question, question.copy(id = "other"))).heading())
    }

    @Test fun onlyWellFormedNonPrivateQuestionsArePreviewed() {
        for (body in listOf(
            "broken", "{", """{"questions":[]}""",
            """{"secret":true,"questions":[{"question":"private"}]}""",
            """{"questions":[{"question":"private","is_secret":true}]}""",
            """{"questions":[{"question":"private"},{"secret":true}]}""",
            """{"questions":[{"question":"private","secret":"false"}]}""",
            "x".repeat(MAX_REQUEST) + approval.detail,
        )) {
            val request = approval.copy(detail = body)
            assertNull(request.questionPreview())
            assertEquals("Proteus хочет задать вопрос", request.preview())
        }
        assertEquals("Команда", approval.copy(title = "Команда").preview())
        assertFalse(Pending.OnDesktop("x", "private").preview().contains("private"))
    }

    @Test fun toolLocalizationDoesNotRewriteHumanMessagesOrToolDiagnostics() {
        val tool = Message("1", "tool", "request_user_input · done", false)
        assertEquals("Ответ на вопрос получен", tool.questionStatus()?.label)
        assertEquals(QuestionStatus.APPROVAL, tool.copy(text = "request_user_input · waiting_approval").questionStatus())
        assertEquals(QuestionStatus.WAITING, tool.copy(text = "request_user_input · approved").questionStatus())
        assertEquals("read · готово", tool.copy(text = "read · done").detailText())
        assertEquals("read · done", tool.copy(text = "read · done", role = "user").detailText())
        assertNull(tool.copy(role = "user").questionStatus())
        assertNull(tool.copy(role = "assistant").questionStatus())
        assertNull(tool.copy(text = tool.text + "\nextra detail").questionStatus())
        assertNull(tool.copy(text = "other · done").questionStatus())
    }

    @Test fun shortViewportReservesRoomForOneActionAndAvoidsASecondBar() {
        for (height in listOf(96, 120, 160, 179, 180, 220, 280, 319, 320, 440, 800)) {
            val layout = ThreadLayout(height)
            val status = if (layout.inlineStop) 0 else 48
            val composer = 56 + 24 * (layout.composerLines - 1) + 2 * layout.composerPaddingDp
            assertTrue("answer at $height dp", status + layout.pendingHeightDp < height)
            assertTrue("send at $height dp", status + composer < height)
            if (height < 180) {
                assertTrue(layout.inlineStop)
                assertEquals(1, layout.composerLines)
            }
        }
    }
}
