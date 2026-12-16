package dev.proteus.remote

// Adapted from OpenCode Android (MIT): HomeView, SessionDrawerContainer,
// SessionDrawerController, DrawerButton and SessionViewHeader.
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

@Composable
fun Workspace(ui: ClientState, client: ClientSession) {
    var sidebar by rememberSaveable { mutableStateOf(true) }
    val scope = rememberCoroutineScope()
    val focus = LocalFocusManager.current
    val settings = LocalOpenSettings.current
    val listState = rememberLazyListState()
    val selected = ui.selected

    BoxWithConstraints(Modifier.fillMaxSize()) {
        // The keyboard shrinks the safe drawing area, not the window. Replacing
        // the sidebar during text entry would dispose its search field and focus.
        val height = LocalWindowInfo.current.containerSize.height
        val wide = maxWidth >= 840.dp && height >= with(LocalDensity.current) { 480.dp.roundToPx() }
        val modal = !wide && selected != null
        // The sheet belongs to this phone layout. Never restore a stale open
        // sheet over a resumed chat or carry a half-finished gesture across layouts.
        val drawer = remember(modal) { DrawerState(DrawerValue.Closed) }
        val sheetVisible by remember(drawer) {
            derivedStateOf { drawer.isOpen || drawer.targetValue == DrawerValue.Open }
        }
        val showing = selected == null || if (wide) sidebar else sheetVisible
        // OpenCode's phone drawer leaves a 56 dp tap target on the session.
        val drawerWidth = minOf(336.dp, (maxWidth - 56.dp).coerceAtLeast(0.dp))
        fun close() {
            focus.clearFocus()
            if (modal) scope.launch { drawer.close() }
        }
        DisposableEffect(showing, selected != null) {
            if (showing && selected != null) client.showDirectory(true)
            onDispose { client.showDirectory(false) }
        }
        LaunchedEffect(modal, showing) {
            if (modal && showing) focus.clearFocus()
        }
        BackHandler(selected != null && ui.prompt == null && !(modal && showing)) { client.select(null) }

        val directory = @Composable {
            SessionDrawer(
                ui = ui, listState = listState, showing = showing,
                // Opening settings must not depend on a cancellable drawer animation.
                openSettings = {
                    settings()
                    if (modal) scope.launch { drawer.close() }
                },
                select = { id -> close(); client.select(id) },
                create = { project -> client.create(project); close() },
                browse = client::folders,
                openFolder = { folder -> client.openFolder(folder); close() },
                createProject = { parent, name -> client.createProject(parent, name); close() },
            )
        }
        val detail = @Composable {
            Column(Modifier.fillMaxSize()) {
                if (selected != null) {
                    SessionHeader(ui, client, if (wide) sidebar else null) {
                        focus.clearFocus()
                        if (wide) sidebar = !sidebar else scope.launch { drawer.open() }
                    }
                    key(ui.draftVisit) { ThreadScreen(ui, client) }
                } else {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        EmptyState("Proteus", "Выберите чат или создайте новый.")
                    }
                }
            }
        }
        when {
            wide -> Row(Modifier.fillMaxSize()) {
                if (showing) {
                    Box(Modifier.width(304.dp).fillMaxHeight()) { directory() }
                    VerticalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                }
                Box(Modifier.weight(1f)) { detail() }
            }
            !modal -> directory()
            else -> ModalNavigationDrawer(
                drawerState = drawer,
                gesturesEnabled = ui.prompt == null,
                scrimColor = MaterialTheme.colorScheme.scrim.copy(alpha = 0.24f),
                drawerContent = {
                    ModalDrawerSheet(
                        drawerState = drawer,
                        modifier = Modifier.width(drawerWidth),
                        drawerShape = ProteusShape.side,
                        drawerContainerColor = MaterialTheme.colorScheme.surfaceContainerLow,
                        windowInsets = WindowInsets(0),
                    ) { directory() }
                },
            ) { detail() }
        }
    }
}

// Updating a cached conversation must not displace the drawer or transcript.
internal val ClientState.showConnectionProgress: Boolean
    get() = !online || (!fresh && thread == null)

internal fun ClientState.connectionLabel() = when {
    phase == Phase.RECONNECTING -> "Восстанавливаем связь…"
    !online -> "Подключение…"
    route == Route.DIRECT -> "Напрямую · P2P"
    route == Route.RELAY -> "Через ретранслятор"
    else -> "Соединение установлено"
}

@Composable
private fun SessionHeader(ui: ClientState, client: ClientSession, sidebar: Boolean?, open: () -> Unit) {
    val id = ui.selected ?: return
    var menu by remember(id) { mutableStateOf(false) }
    var info by rememberSaveable(id) { mutableStateOf(false) }
    val chat = ui.chats.firstOrNull { it.id == id }
    val title = ui.thread?.title?.takeIf { it.isNotBlank() } ?: chat?.displayTitle ?: "Новый чат"
    val project = chat?.workspace?.takeIf { it.isNotBlank() }
    val needsReply = ui.chats.any { it.id != id && it.pending > 0 }
    val context = LocalContext.current
    val settings = LocalOpenSettings.current
    fun copyId() {
        val manager = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        manager.setPrimaryClip(ClipData.newPlainText("ID чата", id))
        if (Build.VERSION.SDK_INT < 33) Toast.makeText(context, "ID скопирован", Toast.LENGTH_SHORT).show()
    }

    Row(
        Modifier.fillMaxWidth().padding(horizontal = 4.dp).heightIn(min = 48.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(48.dp)) {
            IconButton(
                onClick = open, shape = ProteusShape.control,
                modifier = Modifier.semantics { if (needsReply) stateDescription = "Другой чат ждёт ответа" },
            ) {
                Icon(Icons.Rounded.Menu, when (sidebar) {
                    true -> "Скрыть список чатов"
                    false -> "Показать список чатов"
                    null -> "Открыть список чатов"
                })
            }
            if (needsReply) Box(Modifier.align(Alignment.TopEnd).padding(6.dp).size(8.dp)
                .background(AttentionColor, ProteusShape.circle))
        }
        Column(
            Modifier.weight(1f).clip(ProteusShape.control)
                .clickable(role = Role.Button, onClickLabel = "Сведения о чате") { info = true }
                .testTag("session-title").heightIn(min = 48.dp).padding(horizontal = 4.dp, vertical = 4.dp),
            verticalArrangement = Arrangement.Center,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    title, Modifier.weight(1f, fill = false), maxLines = 1, overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold,
                )
                Icon(
                    Icons.Rounded.KeyboardArrowDown, null, Modifier.padding(start = 4.dp).size(16.dp),
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            val subtitle = if (ui.online) project else ui.connectionLabel()
            if (subtitle != null) Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (ui.online && chat != null && LocalAppSettings.current.showProjectIcons) {
                    ProjectFolder(chat, collapsed = false)
                }
                Text(
                    subtitle, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        Box {
            IconButton({ menu = true }, Modifier.testTag("session-menu"), shape = ProteusShape.control) {
                Icon(Icons.Rounded.MoreVert, "Действия чата")
            }
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, shape = ProteusShape.card) {
                DropdownMenuItem(
                    text = { Text("Обновить чат") }, leadingIcon = { Icon(Icons.Rounded.Refresh, null) },
                    enabled = ui.online && ui.sending == null, onClick = { menu = false; client.refresh() },
                )
                DropdownMenuItem(
                    text = { Text("Настройки") }, leadingIcon = { Icon(painterResource(R.drawable.ic_settings), null, Modifier.size(18.dp)) },
                    onClick = { menu = false; settings() },
                )
            }
        }
    }
    if (ui.showConnectionProgress) LinearProgressIndicator(Modifier.fillMaxWidth())

    if (info) AlertDialog(
        shape = ProteusShape.card,
        onDismissRequest = { info = false },
        title = { Text("Сведения о чате") },
        text = {
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp)) {
                SelectionContainer { Text(title, fontWeight = FontWeight.Medium) }
                if (project != null) Text("Проект · $project")
                Text(ui.connectionLabel())
                if (ui.online && ui.fresh) Text(when {
                    ui.thread?.requests?.isNotEmpty() == true -> "Ждёт ответа"
                    ui.thread?.runId != null -> "В работе"
                    else -> "Нет активных задач"
                })
                SelectionContainer { Text(id, style = MaterialTheme.typography.bodySmall) }
            }
        },
        confirmButton = { TextButton({ info = false }, shape = ProteusShape.control) { Text("Закрыть") } },
        dismissButton = { TextButton({ copyId() }, shape = ProteusShape.control) { Text("Скопировать ID") } },
    )
}

@Composable
fun EmptyState(title: String, text: String) {
    Column(Modifier.padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Brand(36.dp)
        Spacer(Modifier.height(12.dp))
        Text(title, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
        Spacer(Modifier.height(6.dp))
        Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
    }
}
