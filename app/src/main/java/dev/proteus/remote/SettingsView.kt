// Adapted from anomalyco/opencode-mobile, android/feature/settings/{SettingsView,SessionsSettingsView}.kt (MIT).
package dev.proteus.remote

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat

private enum class SettingsPage(val title: String) {
    ROOT("Настройки"), APPEARANCE("Оформление"), THEMES("Темы"), SESSIONS("Чаты"), CONNECTION("Подключение")
}

@Composable
internal fun SettingsView(
    ui: ClientState,
    client: ClientSession,
    settings: MobileSettings,
    colors: SettingsColors,
    palettes: Map<Appearance, ColorScheme>,
    dark: Boolean,
    update: (MobileSettings) -> Unit,
    dismiss: () -> Unit,
) {
    var page by rememberSaveable { mutableStateOf(SettingsPage.ROOT) }
    var confirmForget by rememberSaveable { mutableStateOf(false) }
    var confirmReset by rememberSaveable { mutableStateOf(false) }
    val state = rememberSaveableStateHolder()
    val back: () -> Unit = {
        when (page) {
            SettingsPage.ROOT -> dismiss()
            SettingsPage.THEMES -> page = SettingsPage.APPEARANCE
            else -> page = SettingsPage.ROOT
        }
    }
    // A separate modal window keeps the live session, scroll position and draft composed.
    Dialog(
        onDismissRequest = back,
        properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        val view = LocalView.current
        SideEffect {
            (view.parent as? DialogWindowProvider)?.window?.let { window ->
                WindowCompat.getInsetsController(window, view).apply {
                    isAppearanceLightStatusBars = !dark
                    isAppearanceLightNavigationBars = !dark
                }
            }
        }
        CompositionLocalProvider(LocalSettingsColors provides colors, LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
            Box(
                Modifier.fillMaxSize().background(colors.canvas).windowInsetsPadding(WindowInsets.safeDrawing),
                contentAlignment = Alignment.TopCenter,
            ) {
                AnimatedContent(page, transitionSpec = {
                    val sign = if (targetState == SettingsPage.ROOT || initialState == SettingsPage.THEMES) -1 else 1
                    (fadeIn(tween(140)) + slideInHorizontally(tween(170)) { sign * it / 12 }) togetherWith
                        fadeOut(tween(95))
                }, label = "settings-page") { screen ->
                    state.SaveableStateProvider(screen.name) {
                        when (screen) {
                            SettingsPage.THEMES -> ThemesSettingsView(settings, palettes, dark, update, back)
                            else -> SettingsPageScaffold(screen.title, back) {
                                when (screen) {
                                    SettingsPage.ROOT -> rootSections(ui, settings, { page = it }, { confirmReset = true })
                                    SettingsPage.APPEARANCE -> appearanceSections(settings, palettes, dark, update) {
                                        page = SettingsPage.THEMES
                                    }
                                    SettingsPage.SESSIONS -> sessionsSections(settings, update)
                                    SettingsPage.CONNECTION -> connectionSections(
                                        ui, disconnect = { dismiss(); client.disconnect() }, forget = { confirmForget = true },
                                    )
                                    SettingsPage.THEMES -> Unit
                                }
                            }
                        }
                    }
                }
            }
        }
        if (confirmForget) {
            ForgetDialog(client, onForgotten = dismiss) { confirmForget = false }
        }
        if (confirmReset) {
            AlertDialog(
                onDismissRequest = { confirmReset = false },
                title = { Text("Сбросить настройки?") },
                text = { Text("Оформление и настройки чатов вернутся к исходным значениям. Привязка компьютера сохранится.") },
                confirmButton = {
                    TextButton(onClick = { confirmReset = false; update(MobileSettings()) }) { Text("Сбросить") }
                },
                dismissButton = { TextButton(onClick = { confirmReset = false }) { Text("Отмена") } },
            )
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SettingsPageScaffold(
    title: String,
    back: () -> Unit,
    aboveList: (@Composable () -> Unit)? = null,
    content: LazyListScope.() -> Unit,
) {
    Column(
        Modifier.widthIn(max = 720.dp).fillMaxSize().semantics { paneTitle = title },
    ) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(start = 4.dp, end = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = back) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Назад") }
            Text(title, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
        }
        aboveList?.invoke()
        LazyColumn(
            Modifier.fillMaxWidth().weight(1f), contentPadding = PaddingValues(bottom = 24.dp), content = content,
        )
    }
}

private fun ClientState.settingsConnectionLabel() = when (phase) {
    Phase.READY, Phase.CONNECTING, Phase.RECONNECTING -> connectionLabel()
    Phase.OFFLINE -> "Нет подключения"
    Phase.PAIRING -> "Привязка…"
    Phase.FORGETTING -> "Удаление привязки…"
    Phase.LOADING -> "Загрузка…"
    Phase.UNPAIRED -> "Компьютер не привязан"
}

private fun LazyListScope.rootSections(
    ui: ClientState, settings: MobileSettings, open: (SettingsPage) -> Unit, reset: () -> Unit,
) {
    settingsSection("connection") {
        SettingsRowFrame(Modifier.clickable(role = Role.Button) { open(SettingsPage.CONNECTION) }) {
            Brand(26.dp)
            SettingsRowText("Proteus Desktop", ui.settingsConnectionLabel())
            Box(
                Modifier.size(7.dp).background(
                    if (ui.online) MaterialTheme.colorScheme.tertiary else MaterialTheme.colorScheme.outline,
                    ProteusShape.circle,
                )
            )
        }
    }
    settingsSection("preferences", "Клиент") {
        SettingsRow("Оформление", painterResource(R.drawable.ic_appearance), mobileThemes[settings.theme]) { open(SettingsPage.APPEARANCE) }
        SettingsDivider(inset = true)
        SettingsRow("Чаты", painterResource(R.drawable.ic_chat)) { open(SettingsPage.SESSIONS) }
    }
    settingsSection("reset") {
        SettingsRowFrame(Modifier.clickable(role = Role.Button, onClick = reset)) {
            Text("Сбросить настройки", style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
    item("version") {
        val context = LocalContext.current
        val version = remember(context) { context.packageManager.getPackageInfo(context.packageName, 0).versionName }
        Text(
            "Proteus · $version", style = OpenCodeTextStyles.footnote,
            color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center,
            modifier = Modifier.fillMaxWidth().padding(16.dp),
        )
    }
}

@Composable
private fun ConnectionValue(label: String, value: String) {
    SettingsRowFrame {
        Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
        Text(value, Modifier.weight(1.4f, fill = false), style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.End)
    }
}

private fun LazyListScope.connectionSections(
    ui: ClientState, disconnect: () -> Unit, forget: () -> Unit,
) {
    settingsSection("status", "Proteus Desktop") {
        ConnectionValue("Соединение", ui.settingsConnectionLabel())
        SettingsDivider()
        ConnectionValue("Привязка", if (ui.paired) "Сохранена" else "Нет")
        if (ui.online) {
            SettingsDivider()
            ConnectionValue("Чатов", ui.chats.size.toString())
        }
    }
    if (ui.paired && ui.phase != Phase.FORGETTING) {
        settingsSection("device-actions") {
            if (ui.phase != Phase.OFFLINE) {
                SettingsRowFrame(Modifier.clickable(enabled = ui.sending == null, role = Role.Button, onClick = disconnect)) {
                    SettingsRowText("Отключиться", "Привязка к компьютеру сохранится")
                }
                SettingsDivider()
            }
            SettingsRowFrame(Modifier.clickable(enabled = ui.sending == null, role = Role.Button, onClick = forget)) {
                Text("Забыть компьютер", color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
    settingsSection("route", "Передача данных") {
        SettingsRowFrame {
            SettingsRowText(
                "Подключение через iroh",
                "Если прямая связь недоступна, устройства передают зашифрованные данные через ретранслятор.",
            )
        }
        SettingsDivider()
        SettingsRowFrame {
            SettingsRowText(
                "Фоновый режим",
                "При сворачивании приложения телефон отключается. Задачи продолжают выполняться на компьютере.",
            )
        }
    }
}

private fun LazyListScope.sessionsSections(settings: MobileSettings, update: (MobileSettings) -> Unit) {
    settingsSection("composer", "Ввод") {
        SettingsToggleRow("Отправлять по Enter", settings.returnKeySends) { update(settings.copy(returnKeySends = it)) }
    }
    settingsSection("transcript", "Переписка") {
        SettingsMenuRow("Вызовы инструментов", settings.tools, ToolVisibility.entries, { it.title }) {
            update(settings.copy(tools = it))
        }
        SettingsDivider()
        SettingsToggleRow("Отметки времени", settings.showTimestamps) { update(settings.copy(showTimestamps = it)) }
        SettingsDivider()
        SettingsToggleRow("Автопрокрутка", settings.autoScroll) { update(settings.copy(autoScroll = it)) }
        SettingsDivider()
        SettingsToggleRow("Не гасить экран при ответе", settings.keepScreenOn) { update(settings.copy(keepScreenOn = it)) }
    }
    settingsSection("list", "Список чатов") {
        SettingsToggleRow("Группировать по проектам", settings.groupByProject) { update(settings.copy(groupByProject = it)) }
        SettingsDivider()
        SettingsToggleRow("Значки проектов", settings.showProjectIcons) { update(settings.copy(showProjectIcons = it)) }
    }
}
