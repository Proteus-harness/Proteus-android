package dev.proteus.remote

// Adapted from OpenCode Android (MIT): HomeViewDrawer, DrawerSearchPill,
// DrawerStyle and ServerFlowTitle. Proteus keeps one paired computer.
import androidx.activity.compose.BackHandler
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

@Composable
internal fun SessionDrawer(
    ui: ClientState,
    listState: LazyListState,
    showing: Boolean,
    openSettings: () -> Unit,
    select: (String) -> Unit,
    create: (String?) -> Unit,
    browse: suspend (String?) -> ProjectFolders,
    openFolder: (ProjectFolderRef) -> Unit,
    createProject: (ProjectFolderRef, String) -> Unit,
) {
    var browsing by remember { mutableStateOf(false) }
    if (browsing && showing && ui.online && ui.supportsFolders) {
        ProjectBrowser(browse, ui.actionable, { browsing = false }, if (ui.supportsCreateProject) {
            { parent, name ->
                browsing = false
                createProject(parent, name)
            }
        } else null) {
            browsing = false
            openFolder(it)
        }
        return
    }
    LaunchedEffect(showing, ui.online) { if (!showing || !ui.online) browsing = false }
    val grouped = LocalAppSettings.current.groupByProject
    val setGrouped = LocalSetGroupByProject.current
    var search by remember { mutableStateOf("") }
    var searching by remember { mutableStateOf(false) }
    var project by remember(grouped) { mutableStateOf<String?>(null) }
    var filter by remember { mutableStateOf(ChatFilter.ALL) }
    val folded = remember { mutableStateMapOf<String, Boolean>() }
    val directory = remember(ui.chats, search, filter, project) {
        Directory(ui.chats, search, filter, project)
    }
    val scope = rememberCoroutineScope()
    val focus = LocalFocusManager.current
    val colors = MaterialTheme.colorScheme

    fun top() { scope.launch { listState.scrollToItem(0) } }
    fun endSearch() {
        focus.clearFocus()
        searching = false
        search = ""
    }
    fun scopeProject(key: String?) {
        focus.clearFocus()
        project = key
        top()
    }
    fun chooseFilter(next: ChatFilter) {
        focus.clearFocus()
        filter = if (next == filter) ChatFilter.ALL else next
        top()
    }
    LaunchedEffect(directory.visible, directory.project?.groupKey) {
        filter = directory.visible
        project = directory.project?.groupKey
    }
    LaunchedEffect(showing) {
        if (!showing && searching) endSearch()
    }
    BackHandler(showing && ui.prompt == null && (searching || filter != ChatFilter.ALL || project != null)) {
        when {
            searching -> endSearch()
            filter != ChatFilter.ALL -> chooseFilter(ChatFilter.ALL)
            else -> scopeProject(null)
        }
    }
    Column(Modifier.fillMaxSize().background(colors.surfaceContainerLow)) {
        DrawerHeader(
            grouped = grouped, changeGrouping = { setGrouped(it); scopeProject(null) },
            searching = searching, query = search, changeQuery = { search = it; top() },
            beginSearch = { filter = ChatFilter.ALL; searching = true; top() }, endSearch = ::endSearch,
            canCreate = showing && ui.actionable, creating = ui.sending == Action.CREATE,
            newChat = { create(directory.project?.project) },
            openProjects = if (ui.supportsFolders) ({ browsing = true }) else null,
        )
        if (ui.showConnectionProgress) LinearProgressIndicator(Modifier.fillMaxWidth())
        if (ui.chats.isEmpty() && !ui.online) {
            Box(Modifier.weight(1f)) { Working(ui.connectionLabel()) }
        } else LazyColumn(
            modifier = Modifier.fillMaxWidth().weight(1f).testTag("drawer-list"),
            state = listState,
            contentPadding = PaddingValues(top = 4.dp, bottom = 12.dp),
        ) {
            val scoped = directory.project
            if (scoped != null) item(key = "scope") {
                ProjectHeader(
                    scoped, isScope = true, collapsed = false, actionable = showing && ui.actionable,
                    toggle = { scopeProject(null) }, create = { create(scoped.project) },
                )
            }
            if (!searching && (directory.pending > 0 || directory.running > 0)) {
                item(key = "queues") {
                    // Allow large system fonts to wrap without shrinking the tap targets.
                    FlowRow(Modifier.fillMaxWidth().padding(horizontal = 10.dp)) {
                        for (queue in listOf(ChatFilter.PENDING, ChatFilter.RUNNING)) {
                            val count = directory.count(queue)
                            if (count > 0) QueueShortcut(queue, count, directory.visible == queue) { chooseFilter(queue) }
                        }
                    }
                }
            }
            if (directory.recent.isEmpty()) {
                item(key = "empty") {
                    Text(
                        if (ui.chats.isEmpty()) "Здесь появятся ваши чаты" else "Ничего не найдено",
                        modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 16.dp),
                        style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant,
                    )
                }
            } else if (grouped && scoped == null) {
                if (!searching) item(key = "project-title") {
                    Text("Проекты", Modifier.padding(start = 16.dp, top = 4.dp, bottom = 2.dp).semantics { heading() },
                        style = MaterialTheme.typography.labelMedium, color = colors.onSurfaceVariant)
                }
                directory.groups.forEach { (key, group) ->
                    val first = group.first()
                    val canFold = !searching && directory.visible == ChatFilter.ALL
                    val collapsed = canFold && folded[key] == true
                    item(key = "project:$key", contentType = "project") {
                        ProjectHeader(
                            first, isScope = false, collapsed = collapsed, actionable = showing && ui.actionable,
                            toggle = if (canFold) ({ folded[key] = !collapsed }) else null,
                            create = { create(first.project) },
                        )
                    }
                    if (!collapsed) {
                        items(group.take(directory.previewLimit), key = { "chat:${it.id}" }, contentType = { "chat" }) { chat ->
                            SessionCell(chat, ui.selected == chat.id, first, showing) { select(chat.id) }
                        }
                        if (group.size > directory.previewLimit) item(key = "more:$key") {
                            ShowAllRow(first, group.size - directory.previewLimit) { scopeProject(key) }
                        }
                    }
                }
            } else {
                if (scoped == null) item(key = "recent-title") {
                    Text(
                        "Недавние", Modifier.padding(start = 20.dp, top = 18.dp, bottom = 4.dp)
                            .heightIn(min = 34.dp).semantics { heading() },
                        style = MaterialTheme.typography.titleMedium, color = colors.onSurfaceVariant,
                    )
                }
                items(directory.recent, key = { "chat:${it.id}" }, contentType = { "chat" }) { chat ->
                    SessionCell(chat, ui.selected == chat.id, null, showing) { select(chat.id) }
                }
            }
        }
        Row(
            Modifier.fillMaxWidth().heightIn(min = 48.dp).clip(ProteusShape.control)
                .clickable(role = Role.Button, onClick = openSettings).testTag("drawer-settings")
                .padding(horizontal = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(painterResource(R.drawable.ic_settings), null, Modifier.size(17.dp))
            Text("Настройки", style = MaterialTheme.typography.bodyMedium)
        }
    }
}

@Composable
private fun DrawerHeader(
    grouped: Boolean, changeGrouping: (Boolean) -> Unit,
    searching: Boolean, query: String, changeQuery: (String) -> Unit,
    beginSearch: () -> Unit, endSearch: () -> Unit,
    canCreate: Boolean, creating: Boolean, newChat: () -> Unit, openProjects: (() -> Unit)?,
) {
    val focus = LocalFocusManager.current
    val colors = MaterialTheme.colorScheme
    var menu by remember { mutableStateOf(false) }
    val angle by animateFloatAsState(if (menu) 180f else 0f, tween(180), label = "drawer-menu")
    // Keep the header height fixed while the search field replaces its controls.
    Crossfade(
        targetState = searching, modifier = Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 2.dp),
        animationSpec = tween(180), label = "drawer-search",
    ) { searchMode ->
        Row(
            Modifier.fillMaxWidth().heightIn(min = 48.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            if (searchMode) {
                val request = remember { FocusRequester() }
                LaunchedEffect(searching) { if (searching) request.requestFocus() }
                Row(
                    Modifier.weight(1f).clip(ProteusShape.control).background(colors.surfaceContainer)
                        .clickable { request.requestFocus() }.testTag("drawer-search-pill").heightIn(min = 40.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.width(40.dp), contentAlignment = Alignment.Center) {
                        Icon(Icons.Rounded.Search, null, Modifier.size(17.dp))
                    }
                    BasicTextField(
                        value = query, onValueChange = changeQuery,
                        modifier = Modifier.weight(1f).focusRequester(request).padding(end = 8.dp),
                        singleLine = true,
                        textStyle = MaterialTheme.typography.bodyLarge.copy(color = colors.onSurface),
                        cursorBrush = SolidColor(colors.onSurface),
                        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Search),
                        keyboardActions = KeyboardActions(onSearch = { focus.clearFocus() }),
                        decorationBox = { field ->
                            Box(contentAlignment = Alignment.CenterStart) {
                                if (query.isEmpty()) Text("Поиск по чатам и проектам", color = colors.onSurfaceVariant,
                                    maxLines = 1, overflow = TextOverflow.Ellipsis)
                                field()
                            }
                        },
                    )
                }
                IconButton(endSearch, Modifier.testTag("drawer-search-cancel"), shape = ProteusShape.control) {
                    Icon(Icons.Rounded.Close, "Закрыть поиск")
                }
            } else {
                Box(Modifier.weight(1f).padding(start = 6.dp)) {
                    Row(
                        Modifier.heightIn(min = 48.dp).clip(ProteusShape.control)
                            .clickable(role = Role.Button, onClickLabel = "Вид списка чатов") { menu = true },
                        horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(painterResource(R.drawable.ic_chat), null, Modifier.size(17.dp))
                        Text(
                            "Сессии", Modifier.weight(1f, fill = false),
                            style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold,
                            maxLines = 1, overflow = TextOverflow.Ellipsis,
                        )
                        Icon(Icons.Rounded.KeyboardArrowDown, null, Modifier.size(18.dp).rotate(angle))
                    }
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, shape = ProteusShape.card) {
                        listOf(true to "По проектам", false to "Недавние").forEach { (mode, label) ->
                            DropdownMenuItem(
                                text = { Text(label) },
                                trailingIcon = { if (mode == grouped) Icon(Icons.Rounded.Check, null) },
                                onClick = { menu = false; changeGrouping(mode) },
                            )
                        }
                    }
                }
                IconButton(beginSearch, Modifier.testTag("drawer-search"), shape = ProteusShape.control) {
                    Icon(Icons.Rounded.Search, "Поиск по чатам и проектам", Modifier.size(17.dp))
                }
                if (openProjects != null) {
                    IconButton(openProjects, Modifier.testTag("drawer-open-folder"),
                        enabled = canCreate, shape = ProteusShape.control) {
                        Icon(painterResource(R.drawable.ic_folder), "Открыть папку на компьютере", Modifier.size(17.dp))
                    }
                }
                IconButton(newChat, Modifier.testTag("drawer-new-session"),
                    enabled = canCreate, shape = ProteusShape.control) {
                    if (creating) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 1.5.dp)
                    else Icon(Icons.Rounded.Add, "Новый чат", Modifier.size(19.dp))
                }
            }
        }
    }
}
