package dev.proteus.remote

// Adapted from OpenCode Android (MIT): HomeViewDrawer, DrawerSearchPill,
// DrawerStyle and ServerFlowTitle. Proteus keeps one paired computer.
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.Color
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
    select: (String) -> Unit,
    create: (String?) -> Unit,
    browse: suspend (String?) -> ProjectFolders,
    openFolder: (ProjectFolderRef) -> Unit,
) {
    var browsing by remember { mutableStateOf(false) }
    if (browsing && showing && ui.online && ui.supportsFolders) {
        ProjectBrowser(browse, ui.actionable, { browsing = false }) {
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
    val settings = LocalOpenSettings.current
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
        if (!ui.online || !ui.fresh) LinearProgressIndicator(Modifier.fillMaxWidth())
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
            Modifier.padding(horizontal = 8.dp, vertical = 4.dp).clip(ProteusShape.control)
                .clickable(role = Role.Button) { focus.clearFocus(); settings() }.testTag("drawer-settings")
                .heightIn(min = 40.dp).padding(horizontal = 8.dp),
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
    val request = remember { FocusRequester() }
    val colors = MaterialTheme.colorScheme
    var menu by remember { mutableStateOf(false) }
    Box(
        Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 2.dp),
        contentAlignment = Alignment.CenterEnd,
    ) {
        if (!searching) Box(Modifier.fillMaxWidth().padding(start = 6.dp, end = if (openProjects == null) 90.dp else 128.dp)) {
            Row(
                Modifier.heightIn(min = 40.dp).clip(MaterialTheme.shapes.small)
                    .clickable(role = Role.Button, onClickLabel = "Вид списка чатов") { menu = true },
                horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(painterResource(R.drawable.ic_chat), null, Modifier.size(17.dp))
                Text(
                    "Сессии", Modifier.weight(1f, fill = false),
                    style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold,
                    maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
                Icon(Icons.Rounded.KeyboardArrowDown, null, Modifier.size(18.dp))
            }
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                listOf(true to "По проектам", false to "Недавние").forEach { (mode, label) ->
                    DropdownMenuItem(
                        text = { Text(label) },
                        trailingIcon = { if (mode == grouped) Icon(Icons.Rounded.Check, null) },
                        onClick = { menu = false; changeGrouping(mode) },
                    )
                }
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            DrawerControl(
                modifier = (if (searching) Modifier.weight(1f) else Modifier.width(40.dp))
                    .testTag(if (searching) "drawer-search-pill" else "drawer-search"),
                filled = searching,
                onClick = { if (searching) request.requestFocus() else beginSearch() },
            ) {
                Row(Modifier.heightIn(min = 40.dp), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.width(40.dp), contentAlignment = Alignment.Center) {
                        Icon(Icons.Rounded.Search, if (searching) null else "Поиск по чатам и проектам", Modifier.size(17.dp))
                    }
                    if (searching) {
                        LaunchedEffect(Unit) { request.requestFocus() }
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
                }
            }
            if (!searching && openProjects != null) {
                IconButton(openProjects, Modifier.size(40.dp).testTag("drawer-open-folder"), enabled = canCreate) {
                    Icon(androidx.compose.ui.res.painterResource(R.drawable.ic_folder),
                        "Открыть папку на компьютере", Modifier.size(17.dp))
                }
            }
            if (!searching) IconButton(newChat, Modifier.size(40.dp).testTag("drawer-new-session"), enabled = canCreate) {
                if (creating) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 1.5.dp)
                else Icon(Icons.Rounded.Add, "Новый чат", Modifier.size(19.dp))
            }
            AnimatedVisibility(
                visible = searching,
                enter = expandHorizontally() + fadeIn(),
                exit = shrinkHorizontally() + fadeOut(),
            ) {
                DrawerControl(Modifier.size(48.dp).testTag("drawer-search-cancel"), onClick = endSearch) {
                    Box(contentAlignment = Alignment.Center) { Icon(Icons.Rounded.Close, "Закрыть поиск") }
                }
            }
        }
    }
}

@Composable
private fun DrawerControl(
    modifier: Modifier,
    enabled: Boolean = true,
    onClick: () -> Unit,
    filled: Boolean = false,
    content: @Composable () -> Unit,
) {
    Surface(
        modifier = modifier, onClick = onClick, enabled = enabled,
        shape = ProteusShape.control,
        color = if (filled) MaterialTheme.colorScheme.surfaceContainer else Color.Transparent,
        contentColor = MaterialTheme.colorScheme.onSurface.copy(alpha = if (enabled) 1f else 0.55f),
        content = content,
    )
}
