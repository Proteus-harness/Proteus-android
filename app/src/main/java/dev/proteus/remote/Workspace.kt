package dev.proteus.remote

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlinx.coroutines.launch

@Composable
fun Workspace(ui: ClientState, client: ClientSession) {
    var confirm by rememberSaveable { mutableStateOf(false) }
    var search by remember { mutableStateOf("") }
    var filter by remember { mutableStateOf(ChatFilter.ALL) }
    val listState = rememberLazyListState()
    val folded = remember { mutableStateMapOf<String, Boolean>() }
    val directory = remember(ui.chats, search, filter) { Directory(ui.chats, search, filter) }
    LaunchedEffect(directory.visible, filter) { if (filter != directory.visible) filter = directory.visible }
    val scope = rememberCoroutineScope()
    val focus = LocalFocusManager.current
    val drawer = rememberDrawerState(DrawerValue.Closed)
    val selected = ui.selected
    fun close() {
        focus.clearFocus()
        scope.launch { drawer.close() }
    }
    val chats = @Composable {
        Chats(
            ui, listState, directory, search, folded, change = { search = it },
            changeFilter = { filter = it },
            select = { chat ->
                if (selected != null) close() else focus.clearFocus()
                client.select(chat)
            },
            create = { project ->
                client.create(project)
                if (selected != null) close() else focus.clearFocus()
            },
        )
    }
    if (confirm) ForgetDialog(client) { confirm = false }
    if (selected == null) {
        Header(ui, client, { confirm = true })
        if (ui.chats.isEmpty() && !ui.online) {
            Working(if (ui.phase == Phase.RECONNECTING) "Восстанавливаем соединение…" else "Ищем компьютер…")
        } else chats()
        return
    }
    val showing = drawer.isOpen || drawer.targetValue == DrawerValue.Open
    DisposableEffect(showing) {
        if (showing) {
            focus.clearFocus()
            client.showDirectory(true)
        }
        onDispose { if (showing) client.showDirectory(false) }
    }
    BackHandler(ui.prompt == null && !showing) { client.select(null) }
    ModalNavigationDrawer(
        drawerState = drawer, gesturesEnabled = ui.prompt == null,
        drawerContent = {
            ModalDrawerSheet(
                drawerState = drawer, modifier = Modifier.fillMaxWidth(0.91f),
                drawerContainerColor = MaterialTheme.colorScheme.surfaceContainerLow,
                windowInsets = WindowInsets(0),
            ) {
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = 16.dp, end = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Brand(26.dp)
                    Text("Сессии", Modifier.weight(1f).padding(start = 12.dp),
                        style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                    IconButton({ client.create(); close() }, enabled = showing && ui.actionable) {
                        Icon(Icons.Rounded.Add, "Новый чат")
                    }
                    IconButton({ close() }) { Icon(Icons.Rounded.Close, "Закрыть список чатов") }
                }
                HorizontalDivider()
                chats()
            }
        },
    ) {
        Column(Modifier.fillMaxSize()) {
            Header(ui, client, { confirm = true }) {
                focus.clearFocus()
                scope.launch { drawer.open() }
            }
            key(selected) { ThreadScreen(ui, client) }
        }
    }
}

@Composable
private fun Header(ui: ClientState, client: ClientSession, forget: () -> Unit, open: () -> Unit = {}) {
    var menu by remember { mutableStateOf(false) }
    val openAppearance = LocalOpenAppearance.current
    val id = ui.selected
    val title = if (id == null) "Сессии" else {
        ui.thread?.title?.ifBlank { null } ?: ui.chats.find { it.id == id }?.title?.ifBlank { null } ?: "Новый чат"
    }
    Row(
        Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceContainerLowest)
            .heightIn(min = 56.dp).padding(start = 4.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (id == null) {
            Spacer(Modifier.width(12.dp))
            Brand(28.dp)
            Spacer(Modifier.width(12.dp))
        } else {
            IconButton(open) { Icon(Icons.Rounded.Menu, "Открыть список чатов") }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                title, maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.SemiBold,
                style = MaterialTheme.typography.titleMedium,
            )
            val status = when {
                ui.phase == Phase.RECONNECTING -> "Восстанавливаем связь…"
                !ui.online -> "Подключение…"
                ui.route == Route.DIRECT -> "Напрямую · P2P"
                ui.route == Route.RELAY -> "Через ретранслятор"
                else -> "Соединение установлено"
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                val color = when {
                    !ui.online -> MaterialTheme.colorScheme.onSurfaceVariant
                    ui.route == Route.RELAY -> MaterialTheme.colorScheme.secondary
                    else -> MaterialTheme.colorScheme.tertiary
                }
                Box(Modifier.size(7.dp).background(color, CircleShape))
                Spacer(Modifier.width(6.dp))
                Text(status, style = MaterialTheme.typography.labelMedium, color = color, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (id == null && ui.online) {
            IconButton(client::refresh, enabled = ui.actionable) { Icon(Icons.Rounded.Refresh, "Обновить список", Modifier.size(21.dp)) }
            IconButton({ client.create() }, enabled = ui.actionable) {
                if (ui.sending == Action.CREATE) CircularProgressIndicator(Modifier.size(19.dp), strokeWidth = 2.dp)
                else Icon(Icons.Rounded.Add, "Новый чат")
            }
        }
        Box {
            IconButton({ menu = true }) { Icon(Icons.Rounded.MoreVert, "Соединение") }
            DropdownMenu(
                expanded = menu, onDismissRequest = { menu = false },
                containerColor = MaterialTheme.colorScheme.surfaceContainer,
            ) {
                DropdownMenuItem(
                    text = { Text("Тема") },
                    leadingIcon = { Icon(painterResource(R.drawable.ic_appearance), null, Modifier.size(20.dp)) },
                    onClick = { menu = false; openAppearance() },
                )
                HorizontalDivider()
                DropdownMenuItem(
                    text = { Text("Переподключиться") },
                    onClick = { menu = false; client.retry() },
                    enabled = ui.sending == null,
                )
                DropdownMenuItem(
                    text = { Text("Отключиться") },
                    onClick = { menu = false; client.disconnect() },
                    enabled = ui.sending == null,
                )
                HorizontalDivider()
                DropdownMenuItem(
                    text = { Text("Забыть компьютер", color = MaterialTheme.colorScheme.error) },
                    onClick = { menu = false; forget() },
                    enabled = ui.sending == null,
                )
            }
        }
    }
    if (!ui.online || !ui.fresh) LinearProgressIndicator(Modifier.fillMaxWidth()) else HorizontalDivider()
}

@Composable
private fun Chats(
    ui: ClientState,
    listState: LazyListState,
    directory: Directory,
    search: String,
    folded: MutableMap<String, Boolean>,
    change: (String) -> Unit,
    changeFilter: (ChatFilter) -> Unit,
    select: (String) -> Unit,
    create: (String?) -> Unit,
) {
    val groups = directory.groups
    val canFold = search.isBlank() && directory.visible == ChatFilter.ALL
    val focus = LocalFocusManager.current
    val scope = rememberCoroutineScope()
    fun top() { scope.launch { listState.scrollToItem(0) } }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surfaceContainerLow)) {
        if (ui.chats.isNotEmpty() || search.isNotEmpty()) {
            TextField(
                value = search, onValueChange = { change(it); top() }, singleLine = true,
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
                modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 10.dp),
                shape = RoundedCornerShape(10.dp),
                colors = TextFieldDefaults.colors(
                    unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainer,
                    focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                    focusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                    unfocusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                ),
                leadingIcon = { Icon(Icons.Rounded.Search, null, Modifier.size(20.dp)) },
                trailingIcon = {
                    if (search.isNotEmpty()) {
                        IconButton({ change(""); top() }) { Icon(Icons.Rounded.Close, "Очистить поиск") }
                    }
                },
                placeholder = { Text("Поиск по чатам и проектам", fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            )
        }
        if (directory.pending > 0 || directory.running > 0) {
            Row(
                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                ChatFilter.entries.forEach { item ->
                    val count = directory.count(item)
                    if (count > 0) FilterChip(
                        selected = directory.visible == item,
                        onClick = { focus.clearFocus(); changeFilter(item); top() },
                        label = { Text("${item.title}  $count", maxLines = 1, style = MaterialTheme.typography.labelMedium) },
                    )
                }
            }
        }
        if (groups.isEmpty()) {
            Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    EmptyState(
                        if (ui.chats.isEmpty()) "Здесь будут ваши чаты" else "Ничего не найдено",
                        if (ui.chats.isEmpty()) "Создайте чат в текущем проекте компьютера." else "Попробуйте другое название.",
                    )
                    if (ui.chats.isEmpty()) {
                        Button(onClick = { create(null) }, shape = MaterialTheme.shapes.medium, enabled = ui.actionable) {
                            Icon(Icons.Rounded.Add, null)
                            Text("Новый чат", Modifier.padding(start = 8.dp))
                        }
                    }
                }
            }
        } else {
            LazyColumn(
                Modifier.fillMaxWidth().weight(1f), state = listState,
                contentPadding = PaddingValues(start = 8.dp, end = 8.dp, bottom = 16.dp),
            ) {
                groups.forEach { (key, rows) ->
                    val first = rows.first()
                    val collapsed = canFold && folded[key] == true
                    item(key = "project:$key", contentType = "project") {
                        ProjectRow(first, rows.size, collapsed, ui.actionable,
                            toggle = if (canFold) ({ folded[key] = !collapsed }) else null,
                            create = { create(first.project) },
                        )
                    }
                    if (!collapsed) {
                        items(rows, key = { "chat:${it.id}" }, contentType = { "chat" }) { chat ->
                            ChatRow(chat, selected = chat.id == ui.selected) { select(chat.id) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ProjectRow(
    first: ChatSummary, count: Int, collapsed: Boolean, actionable: Boolean,
    toggle: (() -> Unit)?, create: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val project = first.workspace.ifBlank { "Без проекта" }
    val tint = first.hue?.let { angle ->
        val base = scheme.surfaceContainerLow.luminance()
        val ink = Color.hsl(angle.toFloat(), 0.65f, if (base < 0.5f) 0.68f else 0.40f)
        val lum = ink.luminance()
        if ((maxOf(lum, base) + 0.05f) / (minOf(lum, base) + 0.05f) >= 4.5f) ink
        else lerp(ink, scheme.onSurface, 0.45f)
    } ?: scheme.secondary
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier.weight(1f).heightIn(min = 48.dp)
                .then(if (toggle != null) Modifier.clickable(onClickLabel = if (collapsed) "Развернуть" else "Свернуть", onClick = toggle) else Modifier)
                .padding(start = 4.dp, end = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (toggle != null) {
                Icon(Icons.Rounded.KeyboardArrowDown, null, Modifier.size(17.dp).rotate(if (collapsed) -90f else 0f), tint = scheme.onSurfaceVariant)
            }
            Spacer(Modifier.width(5.dp))
            Icon(painterResource(R.drawable.ic_folder), null, Modifier.size(19.dp), tint = tint)
            Spacer(Modifier.width(9.dp))
            Text(project, Modifier.weight(1f, fill = false), maxLines = 1, overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
            Text(count.toString(), Modifier.padding(start = 9.dp), style = MaterialTheme.typography.labelSmall, color = scheme.onSurfaceVariant)
        }
        if (first.project != null) {
            IconButton(create, enabled = actionable) {
                Icon(Icons.Rounded.Add, "Новый чат в проекте $project", Modifier.size(21.dp))
            }
        }
    }
}

@Composable
private fun ChatRow(chat: ChatSummary, selected: Boolean, select: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp).clip(MaterialTheme.shapes.medium)
            .background(if (selected) scheme.surfaceContainerHigh else Color.Transparent).clickable(onClick = select)
            .padding(start = 38.dp, end = 14.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                chat.title.ifBlank { "Новый чат" }, style = MaterialTheme.typography.bodyLarge,
                fontSize = 15.sp, maxLines = 2, overflow = TextOverflow.Ellipsis,
            )
            if (chat.running || chat.pending > 0) {
                Text(
                    if (chat.pending > 0) "Ждёт ответа · ${chat.pending}" else "В работе",
                    color = if (chat.pending > 0) scheme.secondary else scheme.tertiary,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
        Spacer(Modifier.width(10.dp))
        Text(timestamp(chat.updated), color = scheme.onSurfaceVariant, style = MaterialTheme.typography.labelSmall)
    }
}

private fun timestamp(millis: Long): String {
    if (millis <= 0) return ""
    val date = Instant.ofEpochMilli(millis).atZone(ZoneId.systemDefault())
    val today = LocalDate.now()
    if (date.toLocalDate() == today.minusDays(1)) return "Вчера"
    val pattern = when {
        date.toLocalDate() == today -> "HH:mm"
        date.year == today.year -> "d MMM"
        else -> "dd.MM.yy"
    }
    return date.format(DateTimeFormatter.ofPattern(pattern, Locale.forLanguageTag("ru")))
}

@Composable
fun EmptyState(title: String, text: String) {
    Column(Modifier.padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Icon(painterResource(R.drawable.ic_chat), null, Modifier.size(38.dp), tint = MaterialTheme.colorScheme.primary)
        Spacer(Modifier.height(12.dp))
        Text(title, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
        Spacer(Modifier.height(6.dp))
        Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
    }
}
