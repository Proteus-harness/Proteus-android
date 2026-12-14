package dev.proteus.remote

import org.junit.Assert.*
import org.junit.Test

class DirectoryTest {
    private val rows = listOf(
        ChatSummary("a", "Установка", "Alpha", true, 2, 120, "1"),
        ChatSummary("b", "Готово", "Beta", false, 0, 170, "2"),
        ChatSummary("c", "Сборка", "Alpha", true, 0, 180, "3"),
        ChatSummary("d", "Сборка", "Alpha", false, 1, 130, "1"),
    )

    @Test fun pendingIsCountedPerChatAndTakesPriorityOverRunning() {
        val directory = Directory(rows, "", ChatFilter.PENDING)
        assertEquals(2, directory.pending)
        assertEquals(1, directory.running)
        assertEquals(listOf("d", "a"), directory.groups.getValue("1").map { it.id })
        assertEquals(listOf("c"), Directory(rows, "", ChatFilter.RUNNING).groups.values.flatten().map { it.id })
    }

    @Test fun searchPreservesProjectIdentityAndEmptyQueuesReturnToAllChats() {
        val byName = Directory(rows, "  ALphA ", ChatFilter.ALL)
        assertEquals(listOf("3", "1"), byName.groups.keys.toList())
        val byTitle = Directory(rows, "сБорКА", ChatFilter.PENDING)
        assertEquals(1, byTitle.pending)
        assertEquals(1, byTitle.running)
        val answered = Directory(rows.map { it.copy(pending = 0) }, "", ChatFilter.PENDING)
        assertEquals(ChatFilter.ALL, answered.visible)
        assertEquals(4, answered.groups.values.flatten().size)
        assertTrue(Directory(rows, "ничего", ChatFilter.RUNNING).groups.isEmpty())
    }

    @Test fun projectScopeKeepsIdentityAcrossSearchAndIgnoresAStaleProject() {
        val one = Directory(rows, "сборка", ChatFilter.ALL, "1")
        assertEquals("1", one.project?.project)
        assertEquals(listOf("d"), one.recent.map { it.id })
        assertEquals(1, one.pending)
        assertEquals(0, one.running)
        val noHits = Directory(rows, "нет", ChatFilter.ALL, "1")
        assertEquals("1", noHits.project?.project)
        assertTrue(noHits.recent.isEmpty())
        val removed = Directory(rows, "", ChatFilter.ALL, "gone")
        assertNull(removed.project)
        assertEquals(listOf("c", "b", "d", "a"), removed.recent.map { it.id })
    }

    @Test fun projectPreviewDoesNotHideSearchResultsOrActionQueues() {
        val many = List(8) { rows.first().copy(id = it.toString(), updated = it.toLong()) }
        val overview = Directory(many, "", ChatFilter.ALL)
        assertEquals(listOf("7", "6", "5", "4", "3"), overview.groups.getValue("1").take(overview.previewLimit).map { it.id })
        for (directory in listOf(
            Directory(many, "", ChatFilter.PENDING),
            Directory(many, "ALPHA", ChatFilter.ALL),
            Directory(many, "", ChatFilter.ALL, "1"),
        )) assertEquals(8, directory.groups.getValue("1").take(directory.previewLimit).size)
    }

    @Test fun unnamedChatsRemainSearchableByTheirDisplayedLabel() {
        val unnamed = rows.first().copy(title = "", workspace = "", project = null)
        assertEquals(listOf(unnamed), Directory(listOf(unnamed), "новый чат", ChatFilter.ALL).recent)
        assertEquals(listOf(unnamed), Directory(listOf(unnamed), "без проекта", ChatFilter.ALL).recent)
    }
}
