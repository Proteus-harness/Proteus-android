// ConnectionView and PairingActionButton adapted from OpenCode Android, app/AppView.kt (MIT).
package dev.proteus.remote

import android.Manifest
import android.content.ClipboardManager
import android.content.pm.PackageManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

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
    val peer = ui.invitationPeer
    val colors = MaterialTheme.colorScheme
    BackHandler(enabled = peer != null && !manual) { client.dismissInvitation() }
    Intro(
        title = if (peer != null) "Проверьте компьютер" else "Подключить компьютер",
        description = if (peer != null) "Сверьте код с тем, что показан рядом с QR-кодом в Proteus."
            else "Откройте чат в Proteus Desktop и выберите «Настройки → Телефон → Включить доступ».",
        details = {
            if (peer != null) {
                Surface(
                    shape = ProteusShape.card, color = colors.surfaceContainerHigh,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        peer.take(12) + "…" + peer.takeLast(12), Modifier.padding(16.dp),
                        fontFamily = OpenCodeFonts.monospace, style = OpenCodeTextStyles.subheadline,
                        textAlign = TextAlign.Center,
                    )
                }
                Text(
                    "Телефон получит доступ к чатам, запуску задач и подтверждению действий.",
                    style = OpenCodeTextStyles.subheadline, color = colors.onSurfaceVariant,
                )
            } else {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.Lock, null, Modifier.size(15.dp), tint = colors.onSurfaceVariant)
                    Spacer(Modifier.width(6.dp))
                    Text("Одноразовый код действует 5 минут", style = OpenCodeTextStyles.footnote, color = colors.onSurfaceVariant)
                }
            }
        },
    ) {
        if (peer != null) {
            PairingActionButton(client::pair, colors.primary, colors.onPrimary) { Text("Подключить", style = PairingActionLabel) }
            PairingActionButton(client::dismissInvitation, colors.surfaceContainerHigh, colors.onSurface,
                border = BorderStroke(1.dp, colors.outlineVariant)) { Text("Отмена", style = PairingActionLabel) }
        } else {
            PairingActionButton(
                onClick = {
                    client.notice(null)
                    if (context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                        scanner = true
                    } else permission.launch(Manifest.permission.CAMERA)
                },
                container = colors.primary, content = colors.onPrimary,
            ) {
                Icon(painterResource(R.drawable.ic_scan), null, Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
                Text("Сканировать QR-код", style = PairingActionLabel, textAlign = TextAlign.Center)
            }
            PairingActionButton(
                onClick = {
                    val text = runCatching {
                        val clip = context.getSystemService(ClipboardManager::class.java)?.primaryClip
                        if (clip != null && clip.itemCount > 0) clip.getItemAt(0).text?.toString() else null
                    }.getOrNull()
                    if (text.isNullOrBlank()) manual = true else client.review(text)
                },
                container = colors.surfaceContainerHigh, content = colors.onSurface,
                border = BorderStroke(1.dp, colors.outlineVariant),
            ) {
                Icon(painterResource(R.drawable.ic_clipboard), null, Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
                Text("Вставить код", style = PairingActionLabel, textAlign = TextAlign.Center)
            }
            TextButton(shape = ProteusShape.control, onClick = { manual = true }, modifier = Modifier.fillMaxWidth()) {
                Text("Ввести вручную", color = colors.onSurfaceVariant, style = OpenCodeTextStyles.subheadline)
            }
        }
    }
}

@Composable
private fun ManualCode(done: (String?) -> Unit) {
    // A pairing code must never enter savedInstanceState or a remembered clipboard history.
    var value by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    AlertDialog(
        shape = ProteusShape.card,
        onDismissRequest = { done(null) },
        title = { Text("Код подключения") },
        text = {
            LaunchedEffect(focus) { focus.requestFocus() }
            OutlinedTextField(
                modifier = Modifier.fillMaxWidth().focusRequester(focus),
                value = value, onValueChange = { if (it.length <= 2048) value = it },
                label = { Text("Строка из Proteus Desktop") },
                placeholder = { Text("proteus://pair…") },
                visualTransformation = PasswordVisualTransformation(),
                keyboardOptions = KeyboardOptions(
                    keyboardType = KeyboardType.Password, autoCorrectEnabled = false, imeAction = ImeAction.Done,
                ),
                keyboardActions = KeyboardActions(onDone = { if (value.isNotBlank()) done(value) }),
                singleLine = true,
            )
        },
        confirmButton = { TextButton(shape = ProteusShape.control, onClick = { done(value) }, enabled = value.isNotBlank()) { Text("Продолжить") } },
        dismissButton = { TextButton(shape = ProteusShape.control, onClick = { done(null) }) { Text("Отмена") } },
    )
}

@Composable
fun OfflineScreen(client: ClientSession) {
    var confirm by rememberSaveable { mutableStateOf(false) }
    Intro(
        title = "Нет соединения",
        description = "Проверьте, открыт ли Proteus Desktop и включён ли удалённый доступ.",
    ) {
        PairingActionButton(client::retry, MaterialTheme.colorScheme.primary, MaterialTheme.colorScheme.onPrimary) {
            Text("Подключиться", style = PairingActionLabel)
        }
        TextButton(shape = ProteusShape.control, onClick = { confirm = true }, modifier = Modifier.fillMaxWidth()) { Text("Забыть компьютер", color = MaterialTheme.colorScheme.error) }
    }
    if (confirm) ForgetDialog(client) { confirm = false }
}

@Composable
fun ForgetDialog(client: ClientSession, onForgotten: () -> Unit = {}, dismiss: () -> Unit) {
    AlertDialog(
        shape = ProteusShape.card,
        onDismissRequest = dismiss,
        title = { Text("Забыть компьютер?") },
        text = { Text("Ключ телефона и черновики будут удалены. Для нового подключения понадобится другой код. Чаты на компьютере сохранятся.") },
        confirmButton = {
            TextButton(shape = ProteusShape.control, onClick = { dismiss(); client.forget(); onForgotten() }) { Text("Забыть", color = MaterialTheme.colorScheme.error) }
        },
        dismissButton = { TextButton(dismiss, shape = ProteusShape.control) { Text("Отмена") } },
    )
}

@Composable
private fun Intro(
    title: String, description: String,
    details: @Composable ColumnScope.() -> Unit = {},
    actions: @Composable ColumnScope.() -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(vertical = 16.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(Modifier.widthIn(max = 448.dp).fillMaxWidth().padding(horizontal = 24.dp)) {
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Brand(32.dp)
                Text("Proteus", Modifier.weight(1f), style = OpenCodeTextStyles.largeTitle)
                IconButton(LocalOpenSettings.current) {
                    Icon(painterResource(R.drawable.ic_settings), "Настройки", Modifier.size(20.dp),
                        tint = colors.onSurfaceVariant)
                }
            }
            Spacer(Modifier.height(24.dp))
            Text(title, Modifier.semantics { heading() }, style = OpenCodeTextStyles.title2)
            Spacer(Modifier.height(8.dp))
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(description, style = OpenCodeTextStyles.subheadline, color = colors.onSurfaceVariant)
                details()
            }
            Spacer(Modifier.height(24.dp))
            Column(verticalArrangement = Arrangement.spacedBy(8.dp), content = actions)
        }
    }
}

@Composable
private fun PairingActionButton(
    onClick: () -> Unit,
    container: Color,
    content: Color,
    enabled: Boolean = true,
    border: BorderStroke? = null,
    label: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit,
) {
    Button(
        onClick = onClick,
        enabled = enabled,
        // The desktop's button: small radius, not a 16 dp card.
        shape = ProteusShape.control,
        border = border,
        colors = ButtonDefaults.buttonColors(
            containerColor = container,
            contentColor = content,
            // The progress state keeps its fill: the label says what's happening.
            disabledContainerColor = container,
            disabledContentColor = content,
        ),
        contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        modifier = Modifier.fillMaxWidth().heightIn(min = 40.dp),
        content = label,
    )
}

/**
 * The pairing buttons' label. Semibold, a step above the desktop's medium button text: on these
 * full-width buttons, the screen's two main actions, medium read as softer than the copy above.
 */
private val PairingActionLabel get() = OpenCodeTextStyles.subheadline.copy(fontWeight = FontWeight.Medium)
