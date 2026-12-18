package dev.proteus.remote

import android.Manifest
import android.app.Activity
import android.app.Application
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.edit
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/** Main-thread owner. The service holds a lease, not a second connection. */
internal class DesktopLink(private val app: Application) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    val client = ClientSession(scope, IdentityVault(app), IrohConnector, Build.MODEL.trim().take(48).ifEmpty { "Android" })
    private val storage = app.getSharedPreferences("connection", Context.MODE_PRIVATE)
    private val preference = MutableStateFlow(storage.getBoolean("background", false))
    val enabled = preference.asStateFlow()
    private val intent get() = Intent(app, DesktopLinkService::class.java)
    private val notifications get() = app.getSystemService(NotificationManager::class.java)
    private var activity: Activity? = null
    private var starting = false
    private var service: DesktopLinkService? = null
    private var status: BackgroundStatus? = null

    init {
        scope.launch {
            client.state.map(::BackgroundStatus).distinctUntilChanged().collect { next ->
                val previous = status
                status = next
                if (next.phase == Phase.FORGETTING || next.phase == Phase.UNPAIRED) setEnabled(false)
                reconcile()
                service?.display(next, if (activity == null) next.alertAfter(previous) else null)
            }
        }
    }

    fun open(owner: Activity) {
        activity = owner
        notifications.cancel(DesktopLinkService.EVENT)
        client.start()
        reconcile()
    }

    fun close(owner: Activity, recreating: Boolean) {
        if (activity !== owner) return
        activity = null
        if (!recreating) client.stop()
    }

    fun setEnabled(allow: Boolean) {
        if (allow != preference.value) {
            storage.edit { putBoolean("background", allow) }
            preference.value = allow
        }
        reconcile()
    }

    private fun reconcile() {
        if (!preference.value || status?.retain != true || !notifications.areNotificationsEnabled()) {
            if (service != null || starting) {
                service = null
                starting = false
                client.keepConnected(false)
                notifications.cancel(DesktopLinkService.EVENT)
                app.stopService(intent)
            }
            return
        }
        // Android requires the foreground-service start to come from a visible app.
        if (activity == null || service != null || starting) return
        starting = true
        try {
            // The onStop callback can arrive between the successful request
            // and onStartCommand. Transfer ownership without an idle gap.
            if (app.startForegroundService(intent) != null) client.keepConnected(true) else failed()
        } catch (_: RuntimeException) {
            failed()
        }
    }

    fun attach(owner: DesktopLinkService): Boolean {
        starting = false
        val latest = status
        if (!preference.value || latest == null || !latest.retain || !notifications.areNotificationsEnabled()) {
            client.keepConnected(false)
            return false
        }
        service = owner
        client.keepConnected(true)
        owner.display(latest, null)
        return true
    }

    fun detach(owner: DesktopLinkService) {
        if (service !== owner) return
        service = null
        client.keepConnected(false)
        notifications.cancel(DesktopLinkService.EVENT)
    }

    fun failed() {
        starting = false
        client.keepConnected(false)
        setEnabled(false)
        client.notice("Не удалось включить фоновую связь. Проверьте разрешения Android.")
    }
}

@Composable
internal fun BackgroundConnectionRow() {
    val context = LocalContext.current
    val link = (context.applicationContext as ProteusApplication).link
    val enabled by link.enabled.collectAsStateWithLifecycle()
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
        link.setEnabled(allowed)
    }
    val allowed = context.getSystemService(NotificationManager::class.java).areNotificationsEnabled()
    SettingsToggleRow("Оставаться на связи", enabled) { on ->
        when {
            !on || allowed -> link.setEnabled(on)
            Build.VERSION.SDK_INT >= 33 -> permission.launch(Manifest.permission.POST_NOTIFICATIONS)
            else -> link.client.notice("Разрешите уведомления в настройках Android")
        }
    }
    if (!allowed) TextButton(onClick = {
        context.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName))
    }) { Text("Разрешить уведомления в Android") }
}
