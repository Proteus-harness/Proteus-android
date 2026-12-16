package dev.proteus.remote

import org.junit.Assert.*
import org.junit.Test

class FolderNavigationTest {
    private val first = ProjectFolderRef("a", "Работа")
    private val other = ProjectFolderRef("b", "Работа")
    private val nested = ProjectFolderRef("x", "Исходники")
    private val root = ProjectFolders(null, listOf(first, other), false)
    private val inFirst = ProjectFolders(first, listOf(nested), false)

    @Test fun repeatedOrLateClicksCannotAppendARootFolderToTheCurrentPath() {
        val directory = FolderVisit()
        val displayed = FolderPage.Ready(root)
        val entered = directory.enter(directory, displayed, root, first)
        assertEquals(listOf(first), entered.path)
        assertSame(entered, entered.enter(directory, displayed, root, first))
        assertSame(entered, entered.enter(directory, displayed, root, other))
        assertSame(entered, entered.enter(entered, displayed, root, other))
        val child = entered.enter(entered, FolderPage.Ready(inFirst), inFirst, nested)
        assertEquals(listOf(first, nested), child.path)
        assertEquals(first, child.back(child)?.selected)
        assertSame(child, child.back(entered))
    }

    @Test fun openingAndCreationWaitForTheCurrentVisitsFreshReply() {
        val firstVisit = FolderVisit(listOf(first))
        val cached = FolderPage.Checking(inFirst)
        assertEquals(nested, firstVisit.enter(firstVisit, cached, inFirst, nested).selected)
        assertNull(firstVisit.readyProject(firstVisit, cached, first.id))
        assertNull(firstVisit.readyProject(firstVisit, FolderPage.Failed("offline"), first.id))
        val ready = FolderPage.Ready(inFirst)
        assertEquals(first, firstVisit.readyProject(firstVisit, ready, first.id))
        assertNull(firstVisit.readyProject(firstVisit, ready, other.id))
        val returned = FolderVisit(listOf(first))
        assertNull(returned.readyProject(firstVisit, ready, first.id))
        assertSame(returned, returned.enter(firstVisit, ready, inFirst, nested))
        assertEquals(first, returned.readyProject(returned, ready, first.id))
        assertNull(returned.readyProject(returned, FolderPage.Ready(root), first.id))
    }

    @Test fun aCachedRowRemovedByRefreshCanNoLongerBeEntered() {
        val visit = FolderVisit(listOf(first))
        val newFolder = ProjectFolderRef("new", nested.name)
        val refreshed = inFirst.copy(folders = listOf(newFolder), truncated = true)
        val page = FolderPage.Ready(refreshed)
        assertSame(visit, visit.enter(visit, page, inFirst, nested))
        assertSame(visit, visit.enter(visit, page, refreshed, nested))
        assertEquals(newFolder, visit.enter(visit, page, refreshed, newFolder).selected)
    }
}
