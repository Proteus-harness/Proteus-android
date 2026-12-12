package dev.proteus.remote

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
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

@Composable
fun Workspace(ui: ClientState, client: ClientSession) {
    var confirm by rememberSaveable { mutableStateOf(false) }
    var search by remember { mutableStateOf("") }
    val listState = rememberLazyListState()
    val folded = remember { mutableStateMapOf<String, Boolean>() }
    Header(ui, client) { confirm = true }
    if (!ui.online || !ui.fresh) {
        LinearProgressIndicator(Modifier.fillMaxWidth())
    } else {
        HorizontalDivider()
    }
    if (confirm) ForgetDialog(client) { confirm = false }
    when {
        ui.selected != null -> key(ui.selected) { ThreadScreen(ui, client) }
        ui.chats.isEmpty() && !ui.online -> Working(
            if (ui.phase == Phase.RECONNECTING) "Восстанавливаем соединение…" else "Ищем компьютер…",
        )
        else -> Chats(ui, client, listState, search, folded) { search = it }
    }
}

@Composable
private fun Header(ui: ClientState, client: ClientSession, forget: () -> Unit) {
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
            IconButton({ client.select(null) }) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "К списку чатов") }
            Brand(23.dp)
            Spacer(Modifier.width(9.dp))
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
}

@Composable
private fun Chats(
    ui: ClientState,
    client: ClientSession,
    listState: LazyListState,
    search: String,
    folded: MutableMap<String, Boolean>,
    change: (String) -> Unit,
) {
    val groups = remember(ui.chats, search) {
        val query = search.trim()
        ui.chats.filter { it.title.contains(query, true) || it.workspace.contains(query, true) }
            .sortedByDescending { it.updated }
            .groupBy { it.project ?: "legacy:${it.workspace}" }
    }
    LaunchedEffect(search) { if (search.isNotBlank() && groups.isNotEmpty()) listState.scrollToItem(0) }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surfaceContainerLow)) {
        if (ui.chats.isNotEmpty() || search.isNotEmpty()) {
            TextField(
                value = search, onValueChange = change, singleLine = true,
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
                        IconButton({ change("") }) { Icon(Icons.Rounded.Close, "Очистить поиск") }
                    }
                },
                placeholder = { Text("Поиск по чатам и проектам", fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            )
        }
        if (groups.isEmpty()) {
            Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    EmptyState(
                        if (ui.chats.isEmpty()) "Здесь будут ваши чаты" else "Ничего не найдено",
                        if (ui.chats.isEmpty()) "Создайте чат в текущем проекте компьютера." else "Попробуйте другое название.",
                    )
                    if (ui.chats.isEmpty()) {
                        Button(onClick = { client.create() }, shape = MaterialTheme.shapes.medium, enabled = ui.actionable) {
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
                    val collapsed = search.isBlank() && folded[key] == true
                    item(key = "project:$key", contentType = "project") {
                        ProjectRow(first, rows.size, collapsed, ui.actionable,
                            toggle = if (search.isBlank()) ({ folded[key] = !collapsed }) else null,
                            create = { client.create(first.project) },
                        )
                    }
                    if (!collapsed) {
                        items(rows, key = { "chat:${it.id}" }, contentType = { "chat" }) { chat ->
                            ChatRow(chat) { client.select(chat.id) }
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
private fun ChatRow(chat: ChatSummary, select: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(onClick = select)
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
