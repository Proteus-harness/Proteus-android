package dev.proteus.remote

import org.junit.Assert.*
import org.junit.Test

class BackgroundStatusTest {
    @Test fun alertsAreTransitionsNotSnapshotsAndContainNoChatData() {
        val busy = BackgroundStatus(Phase.READY, true, "private-chat", true, null, true)
        val waiting = busy.copy(pending = "private-id")
        val finished = busy.copy(running = false)
        assertNull(waiting.alertAfter(null))
        assertNull(waiting.alertAfter(waiting))
        assertNull(finished.alertAfter(finished))
        assertNull(finished.alertAfter(busy.copy(chat = "other")))
        assertNull(finished.alertAfter(busy.copy(fresh = false)))
        assertNull(busy.copy(fresh = false, running = false).alertAfter(busy))
        assertNotNull(waiting.alertAfter(busy))
        assertNotNull(finished.alertAfter(busy))
        for (text in listOf(waiting.alertAfter(busy)!!, finished.alertAfter(busy)!!, waiting.description)) {
            assertFalse(text.contains("private"))
        }
        assertTrue(busy.copy(phase = Phase.RECONNECTING).retain)
        assertFalse(busy.copy(phase = Phase.OFFLINE).retain)
        assertFalse(busy.copy(paired = false).retain)
    }
}
