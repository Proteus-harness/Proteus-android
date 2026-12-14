package dev.proteus.remote

import org.junit.Assert.*
import org.junit.Test

class WorkspaceNavigationTest {
    @Test
    fun backFromThemePickerReturnsThroughAppearanceBeforeLeavingSettings() {
        val path = generateSequence(SettingsPage.THEMES) { it.parent }.take(4).toList()
        assertEquals(listOf(SettingsPage.THEMES, SettingsPage.APPEARANCE, SettingsPage.ROOT), path)
        assertEquals(SettingsPage.ROOT, SettingsPage.SESSIONS.parent)
        assertEquals(SettingsPage.ROOT, SettingsPage.CONNECTION.parent)
    }

    @Test
    fun cachedChatDoesNotMoveRowsWhileRefreshingOnline() {
        val connecting = ClientState(phase = Phase.READY, selected = "chat")
        val cached = connecting.copy(thread = ChatState("chat", "", null, emptyList(), emptyList(), false))
        assertTrue(connecting.showConnectionProgress)
        assertFalse(cached.showConnectionProgress)
        assertFalse(cached.copy(fresh = true).showConnectionProgress)
        assertTrue(cached.copy(phase = Phase.RECONNECTING).showConnectionProgress)
        assertFalse(ClientState(phase = Phase.READY, fresh = true).showConnectionProgress)
    }
}
