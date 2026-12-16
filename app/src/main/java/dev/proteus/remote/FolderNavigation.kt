package dev.proteus.remote

internal sealed interface FolderPage {
    val listing: ProjectFolders? get() = null

    data class Checking(override val listing: ProjectFolders?) : FolderPage
    data class Ready(override val listing: ProjectFolders) : FolderPage
    data class Failed(val reason: String) : FolderPage
}

// The displayed path, async reply and clicks must belong to the same visit.
internal class FolderVisit(val path: List<ProjectFolderRef> = emptyList()) {
    val selected get() = path.lastOrNull()

    fun accepts(listing: ProjectFolders) = listing.current?.id == selected?.id

    fun back(from: FolderVisit): FolderVisit? = when {
        from !== this -> this
        path.isEmpty() -> null
        else -> FolderVisit(path.dropLast(1))
    }

    fun enter(from: FolderVisit, page: FolderPage, shown: ProjectFolders, child: ProjectFolderRef): FolderVisit =
        if (from === this && accepts(shown) && shown == page.listing && child in shown.folders) {
            FolderVisit(path + child)
        } else this

    fun readyProject(from: FolderVisit, page: FolderPage, expected: String): ProjectFolderRef? =
        if (from === this && page is FolderPage.Ready && accepts(page.listing)) {
            page.listing.current?.takeIf { it.id == expected }
        } else null
}
