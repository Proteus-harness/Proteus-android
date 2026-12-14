// ConnectionView and PairingActionButton adapted from OpenCode Android, app/AppView.kt (MIT).
package dev.proteus.remote

import android.Manifest
import android.content.ClipboardManager
import android.content.pm.PackageManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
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
            else "На компьютере откройте проект в Proteus и выберите «Настройки → Телефон → Включить доступ».",
        details = {
            if (peer != null) {
                Surface(
                    shape = OpenCodeShape.card, color = colors.surfaceContainerHigh,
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
                    style = OpenCodeTextStyles.body, color = colors.onSurfaceVariant,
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
            PairingActionButton(client::dismissInvitation, colors.surfaceContainerHighest, colors.onSurface,
                border = BorderStroke(1.dp, colors.outlineVariant)) { Text("Отмена", style = PairingActionLabel) }
            PairingActionButton(client::pair, colors.primary, colors.onPrimary) { Text("Подключить", style = PairingActionLabel) }
        } else {
            TextButton(onClick = { manual = true }, modifier = Modifier.fillMaxWidth()) {
                Text("Ввести вручную", color = colors.secondary, style = PairingActionLabel)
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
        TextButton({ confirm = true }, modifier = Modifier.fillMaxWidth()) { Text("Забыть компьютер", color = MaterialTheme.colorScheme.error) }
        PairingActionButton(client::retry, MaterialTheme.colorScheme.primary, MaterialTheme.colorScheme.onPrimary) {
            Text("Подключиться", style = PairingActionLabel)
        }
    }
    if (confirm) ForgetDialog(client) { confirm = false }
}

@Composable
fun ForgetDialog(client: ClientSession, onForgotten: () -> Unit = {}, dismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text("Забыть компьютер?") },
        text = { Text("Ключ телефона и черновики будут удалены. Для нового подключения понадобится другой код. Чаты на компьютере сохранятся.") },
        confirmButton = {
            TextButton({ dismiss(); client.forget(); onForgotten() }) { Text("Забыть", color = MaterialTheme.colorScheme.error) }
        },
        dismissButton = { TextButton(dismiss) { Text("Отмена") } },
    )
}

@Composable
private fun Intro(
    title: String, description: String,
    details: @Composable ColumnScope.() -> Unit = {},
    actions: @Composable ColumnScope.() -> Unit,
) {
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val roomy = maxWidth >= 600.dp && maxHeight >= 480.dp
        val flowing = LocalDensity.current.fontScale > 1.5f || maxHeight < 480.dp
        Column(Modifier.fillMaxSize()) {
            Box(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceContainerLowest)
                .heightIn(min = 56.dp), contentAlignment = Alignment.Center) {
                Text(
                    title, style = OpenCodeTextStyles.headline, textAlign = TextAlign.Center,
                    modifier = Modifier.padding(horizontal = 52.dp).semantics { heading() },
                )
                IconButton(LocalOpenSettings.current, modifier = Modifier.align(Alignment.CenterEnd).padding(end = 4.dp)) {
                    Icon(painterResource(R.drawable.ic_settings), "Настройки", Modifier.size(22.dp))
                }
            }
            Column(
                Modifier.weight(1f).fillMaxWidth(),
                verticalArrangement = if (roomy) Arrangement.Center else Arrangement.Top,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Column(
                    Modifier.weight(1f, fill = !roomy).fillMaxWidth().verticalScroll(rememberScrollState()),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Column(
                        Modifier.widthIn(max = COLUMN_WIDTH).fillMaxWidth().padding(24.dp),
                        verticalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Brand(30.dp)
                            Text("Proteus", style = OpenCodeTextStyles.largeTitle, fontWeight = FontWeight.Bold)
                        }
                        Text(description, style = OpenCodeTextStyles.body, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        details()
                        if (flowing) Column(verticalArrangement = Arrangement.spacedBy(12.dp), content = actions)
                    }
                }
                if (!flowing) Column(
                    modifier = Modifier.widthIn(max = COLUMN_WIDTH).fillMaxWidth().padding(horizontal = 24.dp)
                        .padding(top = 12.dp, bottom = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp), content = actions,
                )
            }
        }
    }
}

private val COLUMN_WIDTH = 520.dp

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
        shape = RoundedCornerShape(OpenCodeRadius.fill),
        border = border,
        colors = ButtonDefaults.buttonColors(
            containerColor = container,
            contentColor = content,
            // The progress state keeps its fill: the label says what's happening.
            disabledContainerColor = container,
            disabledContentColor = content,
        ),
        contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 16.dp, vertical = 12.dp),
        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
        content = label,
    )
}

/**
 * The pairing buttons' label. Semibold, a step above the desktop's medium button text: on these
 * full-width buttons, the screen's two main actions, medium read as softer than the copy above.
 */
private val PairingActionLabel get() = OpenCodeTextStyles.callout.copy(fontWeight = FontWeight.SemiBold)
