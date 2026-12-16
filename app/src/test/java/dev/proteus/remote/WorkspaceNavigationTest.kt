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
    fun aSecondBackFromTheOutgoingThemePageCannotSkipAppearance() {
        val root = SettingsVisit()
        val appearance = root.open(root, SettingsPage.APPEARANCE)
        val themes = appearance.open(appearance, SettingsPage.THEMES)
        val returned = themes.back(themes)!!
        assertEquals(SettingsPage.APPEARANCE, returned.page)
        assertSame(returned, returned.back(themes))
        val top = returned.back(returned)!!
        assertEquals(SettingsPage.ROOT, top.page)
        assertNull(top.back(top))
    }

    @Test
    fun aPastVisitToTheSamePageCannotNavigateTheNewVisit() {
        val root = SettingsVisit()
        val appearance = root.open(root, SettingsPage.APPEARANCE)
        val returned = appearance.back(appearance)!!
        assertEquals(root.page, returned.page)
        assertSame(returned, returned.open(root, SettingsPage.SESSIONS))
        assertSame(returned, returned.back(root))
        assertSame(returned, returned.open(returned, SettingsPage.THEMES))
        assertSame(returned, returned.back(null))
        assertFalse(returned.owns(root))
        assertEquals(SettingsPage.SESSIONS, returned.open(returned, SettingsPage.SESSIONS).page)
    }

    @Test
    fun savedPageDoesNotReviveCallbacksFromTheLastVisit() {
        for (page in SettingsPage.entries) {
            val previous = SettingsVisit(page)
            val restored = SettingsVisit.restore(page.name)!!
            assertEquals(page, restored.page)
            assertEquals(page, SettingsVisit.restore(page)?.page)
            assertNotSame(previous, restored)
            assertSame(restored, restored.back(previous))
            assertEquals(page.parent, restored.back(restored)?.page)
        }
        assertNull(SettingsVisit.restore("unknown"))
        assertNull(SettingsVisit.restore(-1))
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
