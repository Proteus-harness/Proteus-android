package dev.proteus.remote

import android.app.Application
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.res.imageResource
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope

class RemoteModel(application: Application) : AndroidViewModel(application) {
    val client = ClientSession(
        viewModelScope, IdentityVault(application), IrohConnector,
        Build.MODEL.trim().take(48).ifEmpty { "Android" },
    )
}

class MainActivity : ComponentActivity() {
    private val model: RemoteModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (Build.VERSION.SDK_INT >= 33) setRecentsScreenshotEnabled(false)
        setContent { Proteus(model.client) }
    }

    override fun onStart() {
        super.onStart()
        model.client.start()
    }

    override fun onStop() {
        if (!isChangingConfigurations) model.client.stop()
        super.onStop()
    }
}

@Composable
private fun Proteus(client: ClientSession) {
    val ui by client.state.collectAsStateWithLifecycle()
    DesktopTheme(ui, client) {
        Surface(Modifier.fillMaxSize()) {
            Box(
                Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing),
                contentAlignment = Alignment.TopCenter,
            ) {
                val workspace = ui.phase == Phase.READY || ui.phase == Phase.CONNECTING || ui.phase == Phase.RECONNECTING
                Column((if (workspace) Modifier else Modifier.widthIn(max = 800.dp)).fillMaxSize()) {
                    if (ui.prompt == null || !ui.online) {
                        ui.notice?.let { Notice(it) { client.notice(null) } }
                    }
                    when (ui.phase) {
                        Phase.LOADING -> Working("Открываем Proteus…")
                        Phase.FORGETTING -> Working("Удаляем привязку…")
                        Phase.UNPAIRED, Phase.PAIRING -> ConnectScreen(ui, client)
                        Phase.OFFLINE -> OfflineScreen(client)
                        Phase.CONNECTING, Phase.RECONNECTING, Phase.READY -> {
                            if (!ui.online && ui.selected == null && ui.chats.isEmpty()) {
                                Box(Modifier.fillMaxSize()) {
                                    Working(ui.connectionLabel())
                                    IconButton(LocalOpenSettings.current, Modifier.align(Alignment.TopEnd), shape = ProteusShape.control) {
                                        Icon(painterResource(R.drawable.ic_settings), "Настройки", Modifier.size(20.dp))
                                    }
                                }
                            } else Workspace(ui, client)
                        }
                    }
                }
            }
        }
        if (ui.online && ui.fresh) ui.prompt?.let { PromptDialog(it, ui, client) }
    }
}

@Composable
fun Brand(size: Dp) {
    Image(
        bitmap = ImageBitmap.imageResource(R.drawable.ic_proteus), contentDescription = null,
        modifier = Modifier.size(size), filterQuality = FilterQuality.None,
    )
}

@Composable
fun Notice(message: String, dismiss: () -> Unit) {
    Surface(
        color = MaterialTheme.colorScheme.tertiaryContainer,
        contentColor = MaterialTheme.colorScheme.onTertiaryContainer,
        shape = ProteusShape.card,
        modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(message, Modifier.weight(1f).padding(start = 16.dp, top = 12.dp, bottom = 12.dp), style = MaterialTheme.typography.bodyMedium)
            IconButton(onClick = dismiss, shape = ProteusShape.control) { Icon(Icons.Rounded.Close, "Закрыть уведомление") }
        }
    }
}

@Composable
fun Working(label: String) {
    Column(Modifier.fillMaxSize(), Arrangement.Center, Alignment.CenterHorizontally) {
        CircularProgressIndicator(Modifier.size(28.dp), strokeWidth = 2.dp)
        Spacer(Modifier.height(16.dp))
        Text(label, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
