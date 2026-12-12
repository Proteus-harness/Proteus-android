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
}
