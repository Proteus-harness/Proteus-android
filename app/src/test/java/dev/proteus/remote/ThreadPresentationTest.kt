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

    @Test fun aFoldedOrHiddenFinalToolCarriesOneFooterForOnlyTheAssistantParts() {
        val utc = java.time.ZoneOffset.UTC
        val settings = MobileSettings()
        val step = Message("step", "tool", "exec · done", false)
        val end = step.copy(id = "last", timestampMs = 60_000L, turn = TurnInfo(24.8, "Orion"))
        val rows = listOf(message(0), step, message(1), step, end, Message("queued-next", "user", "…", false))
        for (visibility in ToolVisibility.entries) {
            val footer = threadRows(rows, visibility, completeTail = true).mapNotNull { it.footer }.single()
            assertEquals(listOf("Строка 0", "Строка 1"), footer.answer)
            assertEquals("00:01  ·  24,8 TPS  ·  Orion", footer.caption(settings, utc))
            assertEquals("Orion", footer.caption(settings.copy(showTimestamps = false, showTps = false), utc))
            assertEquals("00:01  ·  24,8 TPS", footer.caption(settings.copy(showModel = false), utc))
        }
        val tiny = TurnFooter(message(2).copy(turn = TurnInfo(0.01)), emptyList())
        assertEquals("<0,1 TPS", tiny.caption(settings, utc))
    }

    @Test fun queuedInputDoesNotCloseTheTurnOrMixTwoRepliesOnALegacyDesktop() {
        val pending = Message("queued-q", "user", "В очереди · Далее", false)
        val rows = listOf(message(1), pending)
        assertTrue(threadRows(rows, ToolVisibility.COMPACT).none { it.footer != null })
        val next = rows.first().copy(id = "q", role = "user")
        val settled = threadRows(listOf(message(1), next, message(2)), ToolVisibility.COMPACT, completeTail = true)
        assertEquals(listOf(listOf("Строка 1"), listOf("Строка 2")), settled.mapNotNull { it.footer?.answer })
    }

    @Test fun bottomAndReadingAnchorsSurviveSendStreamingAndTheSlidingWindow() {
        val old = List(100, ::message)
        val initial = threadRows(old, ToolVisibility.COMPACT)
        val bottom = initial.last().key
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
            val rows = threadRows(messages.takeLast(100), ToolVisibility.COMPACT)
            assertNull(rows.last().message)
            assertEquals(bottom, rows.last().key)
            assertEquals(messages.last(), rows[rows.lastIndex - 1].message)
            assertEquals(old[45], rows.single { it.key == history }.message)
            assertEquals(messages.takeLast(100), rows.mapNotNull { it.message })
        }
    }

    @Test fun repeatedAndOpaqueMessageIdsNeverCollideWithTheBottomOrTruncationNotice() {
        val messages = listOf("bottom", "bottom", "truncated", "0:bottom").map { message(1).copy(id = it) }
        val keys = threadRows(messages, ToolVisibility.COMPACT).map { it.key } + "truncated"
        assertEquals(keys.size, keys.distinct().size)
        assertEquals(threadRows(emptyList(), ToolVisibility.COMPACT).last().key, keys[keys.lastIndex - 1])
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
            val field = 24 * layout.composerLines
            assertEquals(if (height < 180) 0 else 54, layout.composerReserveDp)
            val dock = maxOf(48, field + layout.composerReserveDp)
            val composer = dock + 4 + 2 * layout.composerPaddingDp
            assertTrue("answer at $height dp", status + layout.pendingHeightDp < height)
            assertTrue("send at $height dp", status + composer < height)
            if (height < 180) {
                assertTrue(layout.inlineStop)
                assertEquals(1, layout.composerLines)
            }
        }
    }

    @Test fun groupingKeepsActionsInServiceOrderAndQuestionsOutsideTheFold() {
        val first = Message("tool", "tool", "read_file · done", false)
        val last = first.copy(text = "apply_patch · failed")
        val question = first.copy(text = "request_user_input · waiting_input")
        val input = listOf(message(0), first, last, question, first, message(1))
        val compact = threadRows(input, ToolVisibility.COMPACT)
        assertEquals(listOf(first, last), compact[1].steps)
        assertEquals("failed", compact[1].steps.chainStatus())
        assertEquals(question, compact[2].message)
        assertEquals(compact.size, compact.map { it.key }.distinct().size)
        assertEquals(compact, threadRows(input, ToolVisibility.EXPANDED))
        val hidden = threadRows(input, ToolVisibility.HIDDEN)
        assertEquals(listOf(message(0), question, message(1)), hidden.mapNotNull { it.message })
    }

    @Test fun hiddenAndGroupedCallsKeepTheOrdinalsOfVisibleRepeatedIds() {
        val answer = Message("same", "assistant", "Ответ", true)
        val legacy = Message("same", "tool", "read · done", false)
        val solo = legacy.copy(toolLayout = ToolLayout())
        val question = legacy.copy(toolName = "request_user_input", text = "waiting_input")
        val input = listOf(legacy, answer, legacy, solo, legacy, question, answer)
        val hidden = threadRows(input, ToolVisibility.HIDDEN)
        val compact = threadRows(input, ToolVisibility.COMPACT)
        assertEquals(listOf("1:same", "5:same", "6:same", "bottom"), hidden.map { it.key })
        assertEquals(listOf("tools:0:same", "1:same", "tools:2:same", "tools:4:same", "5:same", "6:same", "bottom"),
            compact.map { it.key })
        assertEquals(listOf(legacy, solo), compact[2].steps)
        assertEquals(question, hidden[1].message)
    }

    @Test fun desktopChainsUseParentReferencesAndKeepInterleavedToolsInPlace() {
        fun call(id: String, name: String, parent: String? = null, group: String? = "root") =
            Message(id, "tool", name, false, toolName = name, toolStatus = "done",
                toolLayout = ToolLayout(chain = group, parent = parent))
        val run = listOf(call("root", "code_mode"), call("parallel", "read_file"),
            call("inner", "code_mode", "root"), call("leaf", "search", "inner"))
        val rows = callRows(run)
        assertEquals(listOf(0, 0, 1, 2), rows.map { it.depth })
        assertEquals(listOf(0, 2), rows.last().parents)
        assertTrue(callRows(run.takeLast(1)).single().parents.isEmpty())
        assertEquals(listOf(1, 0, 1, 0), rows.map { it.childCount })
        val solo = call("terminal", "exec_command", group = null)
        val groups = threadRows(run + solo + call("other", "search", group = "other"), ToolVisibility.COMPACT)
        assertEquals(listOf(4, 1, 1), groups.filter { it.message != null }.map { it.steps.size })
        assertEquals("Инструменты · 4", run.chainTitle(false))
        assertEquals("Code Mode", run.first().callName)
        val active = run + solo.copy(toolStatus = "running")
        assertEquals("Команда · 5", active.chainTitle(false))
        assertEquals("Инструменты · 5", active.chainTitle(true))
        assertEquals("running", (active + solo.copy(toolStatus = "failed")).chainStatus())
    }

    @Test fun nestedCountsUseTheClosestVisibleCodeModeAncestorAndNotTheWireCount() {
        fun call(id: String, name: String, parent: String? = null) =
            Message(id, "tool", name, false, toolName = name, toolLayout = ToolLayout(parent = parent, calls = 9))
        val inner = call("inner", "code_mode", "plain")
        val steps = listOf(
            call("outer", "code_mode"), call("plain", "read", "outer"), inner,
            call("leaf", "read", "inner"), call("unseen", "read", "missing"),
            call("inner", "ordinary"), call("latest-ref", "read", "inner"),
        )
        val rows = callRows(steps)
        assertEquals(listOf(2, 0, 1, 0, 0, 0, 0), rows.map { it.childCount })
        assertEquals(listOf(0, 2), rows[3].parents)
        assertTrue(rows.last().parents.isEmpty())
        assertEquals(9, rows[0].call.toolLayout?.calls)
        assertEquals(0, callRows(steps.takeLast(1)).single().childCount)
    }

    @Test fun timestampsReturnAfterAnHourOfInactivityOrOnTheNextDay() {
        val user = message(12).copy(role = "user", timestampMs = 0)
        val answer = message(13).copy(timestampMs = 30 * 60_000L)
        val next = user.copy(id = "14", timestampMs = 60 * 60_000L)
        val afterPause = user.copy(id = "15", timestampMs = 120 * 60_000L)
        val tomorrow = user.copy(id = "16", timestampMs = 24 * 60 * 60_000L)
        val missing = user.copy(id = "17", timestampMs = null)
        val stamps = threadTimestamps(listOf(user, answer, next, afterPause, tomorrow, missing), java.time.ZoneOffset.UTC)
        assertEquals(setOf(user, afterPause, tomorrow), stamps.keys)
        assertEquals("02:00", stamps[afterPause])
        assertTrue(stamps.getValue(tomorrow).endsWith("00:00"))
    }
}
