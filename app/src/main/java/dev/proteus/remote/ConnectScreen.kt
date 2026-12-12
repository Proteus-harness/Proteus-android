package dev.proteus.remote

import android.Manifest
import android.content.ClipboardManager
import android.content.pm.PackageManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun ConnectScreen(ui: ClientState, client: ClientSession) {
    val context = LocalContext.current
    var scanner by rememberSaveable { mutableStateOf(false) }
    var manual by rememberSaveable { mutableStateOf(false) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) scanner = true
        else client.notice("Камера недоступна. Вставьте код или разрешите камеру в настройках Android.")
    }
    if (scanner) {
        Scanner { result ->
            scanner = false
            when (result) {
                null -> Unit
                "" -> client.notice("Не удалось открыть камеру. Вставьте код подключения.")
                else -> client.review(result)
            }
        }
        return
    }
    if (manual) {
        ManualCode { text ->
            manual = false
            if (text != null) client.review(text)
        }
    }
    if (ui.phase == Phase.PAIRING) {
        Working("Подключаем телефон…")
        return
    }
    val review = ui.invitationPeer != null
    BackHandler(enabled = review && !manual) { client.dismissInvitation() }
    Intro(
        title = if (review) "Проверьте компьютер" else "Подключить компьютер",
        description = if (review) "Сверьте код с тем, что показан рядом с QR-кодом в Proteus."
            else "На компьютере откройте настройки Proteus и включите доступ с телефона.",
    ) {
        val peer = ui.invitationPeer
        if (peer != null) {
            Surface(
                shape = MaterialTheme.shapes.large, color = MaterialTheme.colorScheme.surfaceContainer,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(
                    peer.take(12) + "…" + peer.takeLast(12), Modifier.padding(16.dp),
                    fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodyMedium,
                    textAlign = TextAlign.Center,
                )
            }
            Spacer(Modifier.height(14.dp))
            Text(
                "Телефон получит доступ к чатам, запуску задач и подтверждению действий.",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(22.dp))
            Button(
                onClick = client::pair, modifier = Modifier.fillMaxWidth().heightIn(min = 50.dp),
                shape = MaterialTheme.shapes.medium,
            ) { Text("Подключить") }
            TextButton(onClick = client::dismissInvitation, modifier = Modifier.fillMaxWidth()) { Text("Отмена") }
        } else {
            Row(
                Modifier.fillMaxWidth().padding(bottom = 24.dp), verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(painterResource(R.drawable.ic_settings), null, Modifier.size(19.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Text("Настройки", style = MaterialTheme.typography.labelLarge)
                Text("›", color = MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 18.sp)
                Text("Телефон", style = MaterialTheme.typography.labelLarge)
            }
            Button(
                onClick = {
                    client.notice(null)
                    if (context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                        scanner = true
                    } else permission.launch(Manifest.permission.CAMERA)
                },
                modifier = Modifier.fillMaxWidth().heightIn(min = 50.dp),
                shape = MaterialTheme.shapes.medium,
            ) {
                Icon(painterResource(R.drawable.ic_scan), null)
                Spacer(Modifier.width(10.dp))
                Text("Сканировать QR-код", fontSize = 16.sp)
            }
            Spacer(Modifier.height(10.dp))
            Button(
                colors = ButtonDefaults.buttonColors(
                    containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                    contentColor = MaterialTheme.colorScheme.onSurface,
                ),
                onClick = {
                    val text = runCatching {
                        val clip = context.getSystemService(ClipboardManager::class.java)?.primaryClip
                        if (clip != null && clip.itemCount > 0) clip.getItemAt(0).text?.toString() else null
                    }.getOrNull()
                    if (text.isNullOrBlank()) manual = true else client.review(text)
                },
                modifier = Modifier.fillMaxWidth().heightIn(min = 50.dp),
                shape = MaterialTheme.shapes.medium,
            ) {
                Icon(painterResource(R.drawable.ic_clipboard), null)
                Spacer(Modifier.width(10.dp))
                Text("Вставить код", fontSize = 16.sp)
            }
            TextButton(onClick = { manual = true }, modifier = Modifier.fillMaxWidth()) {
                Text("Ввести вручную", color = MaterialTheme.colorScheme.secondary)
            }
            Spacer(Modifier.height(16.dp))
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            Spacer(Modifier.height(16.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.Lock, null, Modifier.size(15.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.width(6.dp))
                Text("Одноразовый код действует 5 минут", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

@Composable
private fun ManualCode(done: (String?) -> Unit) {
    // A pairing code must never enter savedInstanceState or a remembered clipboard history.
    var value by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = { done(null) },
        title = { Text("Код подключения") },
        text = {
            OutlinedTextField(
                value = value, onValueChange = { if (it.length <= 2048) value = it },
                label = { Text("Строка из Proteus Desktop") },
                placeholder = { Text("proteus://pair…") },
                visualTransformation = PasswordVisualTransformation(),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
                singleLine = true,
            )
        },
        confirmButton = { TextButton({ done(value) }, enabled = value.isNotBlank()) { Text("Продолжить") } },
        dismissButton = { TextButton({ done(null) }) { Text("Отмена") } },
    )
}

@Composable
fun OfflineScreen(client: ClientSession) {
    var confirm by rememberSaveable { mutableStateOf(false) }
    Intro(
        title = "Нет соединения",
        description = "Проверьте, открыт ли Proteus Desktop и включён ли удалённый доступ.",
    ) {
        Button(client::retry, Modifier.fillMaxWidth().heightIn(min = 50.dp), shape = MaterialTheme.shapes.medium) { Text("Подключиться") }
        TextButton({ confirm = true }, modifier = Modifier.fillMaxWidth()) { Text("Забыть компьютер", color = MaterialTheme.colorScheme.error) }
    }
    if (confirm) ForgetDialog(client) { confirm = false }
}

@Composable
fun ForgetDialog(client: ClientSession, dismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text("Забыть компьютер?") },
        text = { Text("Ключ телефона и черновики будут удалены. Для нового подключения понадобится другой код. Чаты на компьютере сохранятся.") },
        confirmButton = {
            TextButton({ dismiss(); client.forget() }) { Text("Забыть", color = MaterialTheme.colorScheme.error) }
        },
        dismissButton = { TextButton(dismiss) { Text("Отмена") } },
    )
}

@Composable
private fun Intro(title: String, description: String, actions: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxSize()) {
        Surface(color = MaterialTheme.colorScheme.surfaceContainerLowest) {
            Row(
                Modifier.fillMaxWidth().heightIn(min = 54.dp).padding(start = 16.dp, end = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Brand(28.dp)
                Spacer(Modifier.width(10.dp))
                Text("Proteus", Modifier.weight(1f), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                IconButton(LocalOpenAppearance.current) {
                    Icon(painterResource(R.drawable.ic_appearance), "Тема", Modifier.size(22.dp))
                }
            }
        }
        Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
            Column(
                Modifier.widthIn(max = 460.dp).fillMaxWidth().verticalScroll(rememberScrollState())
                    .padding(horizontal = 24.dp, vertical = 24.dp),
            ) {
                Text(title, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.SemiBold)
                Spacer(Modifier.height(10.dp))
                Text(description, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.height(16.dp))
                actions()
            }
        }
    }
}
