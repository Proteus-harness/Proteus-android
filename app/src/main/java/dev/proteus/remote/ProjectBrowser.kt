package dev.proteus.remote

import androidx.activity.compose.BackHandler
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.Add
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException

@Composable
internal fun ProjectBrowser(
    browse: suspend (String?) -> ProjectFolders,
    enabled: Boolean,
    dismiss: () -> Unit,
    create: ((ProjectFolderRef, String) -> Unit)?,
    open: (ProjectFolderRef) -> Unit,
) {
    var path by remember { mutableStateOf(emptyList<ProjectFolderRef>()) }
    // Keep recent listings while walking back through the picker. Always revalidate before creation.
    val recent = remember { linkedMapOf<String?, ProjectFolders>() }
    var page by remember(path) { mutableStateOf(recent[path.lastOrNull()?.id]) }
    var naming by remember(path) { mutableStateOf(false) }
    var checked by remember(path) { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val colors = MaterialTheme.colorScheme
    val selected = path.lastOrNull()
    fun back() {
        if (path.isEmpty()) dismiss() else path = path.dropLast(1)
    }
    BackHandler { back() }
    LaunchedEffect(path) {
        error = null
        try {
            val fresh = browse(selected?.id)
            page = fresh
            recent[selected?.id] = fresh
            if (recent.size > 12) recent.remove(recent.keys.first())
            checked = true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            page = null
            error = if (e is ServerError && e.code == "not_found") "Папка больше недоступна."
                else "Не удалось открыть папки на компьютере."
        }
    }
    Column(Modifier.fillMaxSize().background(colors.surfaceContainerLow).padding(horizontal = 8.dp)) {
        Row(Modifier.fillMaxWidth().heightIn(min = 44.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(::back, Modifier.size(40.dp)) {
                Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Назад", Modifier.size(18.dp))
            }
            Column(Modifier.weight(1f)) {
                Text(selected?.name ?: "Папки на ПК", style = MaterialTheme.typography.titleSmall,
                    maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                if (path.size > 1) Text(path.dropLast(1).joinToString(" / ") { it.name },
                    style = MaterialTheme.typography.labelMedium, color = colors.onSurfaceVariant,
                    maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (selected != null && create != null) {
                IconButton({ naming = true }, Modifier.size(42.dp), enabled = enabled && checked) {
                    Icon(Icons.Rounded.Add, "Создать папку", Modifier.size(20.dp))
                }
            }
        }
        val listing = page?.takeIf { it.current?.id == selected?.id }
        if (listing == null && error == null) LinearProgressIndicator(Modifier.fillMaxWidth().height(2.dp))
        Crossfade(listing, Modifier.weight(1f), animationSpec = tween(220), label = "folders") { shown ->
            if (shown == null || shown.folders.isEmpty()) {
                Text(error ?: when {
                    shown == null -> ""
                    shown.current == null -> "Нет доступных папок."
                    else -> "Нет вложенных папок."
                }, Modifier.padding(12.dp), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
            } else key(shown.current?.id) {
                LazyColumn(Modifier.fillMaxSize()) {
                    items(shown.folders, key = { it.id }) { child ->
                        Row(
                            Modifier.fillMaxWidth().clip(MaterialTheme.shapes.small)
                                .clickable(enabled = enabled && shown == listing, role = Role.Button) { path = path + child }
                                .heightIn(min = 40.dp).padding(horizontal = 10.dp, vertical = 5.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(painterResource(R.drawable.ic_folder_closed), null, Modifier.size(16.dp), colors.secondary)
                            Column(Modifier.weight(1f)) {
                                Text(child.name, style = MaterialTheme.typography.bodyMedium,
                                    maxLines = 2, overflow = TextOverflow.Ellipsis)
                                child.subtitle?.let { Text(it, style = MaterialTheme.typography.bodySmall,
                                    color = colors.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                            }
                            Icon(Icons.Rounded.KeyboardArrowRight, null, Modifier.size(15.dp), colors.onSurfaceVariant)
                        }
                    }
                    if (shown.truncated) item {
                        Text("Показана часть папок", Modifier.padding(12.dp),
                            style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
                    }
                }
            }
        }
        listing?.current?.let { project ->
            if (naming && create != null) {
                NameProject(project, listing.folders, dismiss = { naming = false }) { create(project, it) }
            }
            Button({ open(project) }, Modifier.fillMaxWidth().padding(vertical = 8.dp),
                enabled = enabled && checked, shape = ProteusShape.control) { Text("Открыть как проект") }
        }
    }
}

internal fun validFolderName(name: String): Boolean =
    name.isNotEmpty() && name == name.trim() && !name.startsWith('.') &&
        name.codePointCount(0, name.length) <= 128 && name.encodeToByteArray().size <= 255 &&
        name.none { it.isISOControl() || it == '/' || it.code == 92 ||
            it.code in 0x202a..0x202e || it.code in 0x2066..0x2069 }

@Composable
private fun NameProject(
    parent: ProjectFolderRef, children: List<ProjectFolderRef>, dismiss: () -> Unit, create: (String) -> Unit,
) {
    val focus = remember { FocusRequester() }
    var name by remember { mutableStateOf("") }
    val clean = name.trim()
    val error = when {
        clean.isEmpty() -> null
        !validFolderName(clean) -> "Введите одно имя без пути и точки в начале"
        children.any { it.name == clean } -> "Такая папка уже есть"
        else -> null
    }
    val valid = clean.isNotEmpty() && error == null
    AlertDialog(
        onDismissRequest = dismiss, shape = ProteusShape.card,
        containerColor = MaterialTheme.colorScheme.surfaceContainer,
        title = { Text("Новая папка", style = MaterialTheme.typography.titleMedium) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("В папке «${parent.name}» на ПК", style = MaterialTheme.typography.bodyMedium)
                OutlinedTextField(
                    name, { if (it.length <= 256) name = it }, Modifier.fillMaxWidth().focusRequester(focus),
                    placeholder = { Text("Имя проекта") }, singleLine = true, isError = error != null,
                    shape = ProteusShape.control, keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { if (valid) create(clean) }),
                )
                error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
            }
            LaunchedEffect(Unit) { focus.requestFocus() }
        },
        confirmButton = {
            Button({ create(clean) }, enabled = valid, shape = ProteusShape.control) { Text("Создать и открыть") }
        },
        dismissButton = { TextButton(dismiss, shape = ProteusShape.control) { Text("Отмена") } },
    )
}
