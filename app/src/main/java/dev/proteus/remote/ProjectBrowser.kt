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
    open: (ProjectFolderRef) -> Unit,
) {
    var path by remember { mutableStateOf(emptyList<ProjectFolderRef>()) }
    var page by remember { mutableStateOf<ProjectFolders?>(null) }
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
            page = browse(selected?.id)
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
            Text(selected?.name ?: "Папки на ПК", Modifier.weight(1f),
                style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
        }
        val listing = page?.takeIf { it.current?.id == selected?.id }
        if (listing == null && error == null) LinearProgressIndicator(Modifier.fillMaxWidth().height(2.dp))
        Crossfade(listing, Modifier.weight(1f), animationSpec = tween(140), label = "folders") { shown ->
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
                                .clickable(enabled = enabled && shown === listing, role = Role.Button) { path = path + child }
                                .heightIn(min = 40.dp).padding(horizontal = 10.dp, vertical = 5.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(painterResource(R.drawable.ic_folder_closed), null, Modifier.size(16.dp), colors.secondary)
                            Text(child.name, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium,
                                maxLines = 2, overflow = TextOverflow.MiddleEllipsis)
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
            Button({ open(project) }, Modifier.fillMaxWidth().padding(vertical = 8.dp),
                enabled = enabled, shape = MaterialTheme.shapes.small) { Text("Открыть как проект") }
        }
    }
}
