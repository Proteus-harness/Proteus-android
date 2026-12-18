// Adapted from anomalyco/opencode-mobile, android/feature/settings/{SettingsView,SessionsSettingsView}.kt (MIT).
package dev.proteus.remote

import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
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
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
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

private val settingsVisitSaver = Saver<SettingsVisit, Any>(
    save = { it.page.name },
    restore = { SettingsVisit.restore(it) },
)

@Composable
internal fun SettingsView(
    ui: ClientState,
    client: ClientSession,
    settings: MobileSettings,
    colors: SettingsColors,
    palettes: Map<Appearance, ColorScheme>,
    dark: Boolean,
    update: UpdateMobileSettings,
    dismiss: () -> Unit,
) {
    var visit by rememberSaveable(stateSaver = settingsVisitSaver) { mutableStateOf(SettingsVisit()) }
    var confirmForget by rememberSaveable { mutableStateOf(false) }
    var confirmReset by rememberSaveable { mutableStateOf(false) }
    val state = rememberSaveableStateHolder()
    fun close() {
        visit = SettingsVisit()
        dismiss()
    }

    fun back(from: SettingsVisit?): Boolean {
        val next = visit.back(from)
        if (next === visit) return false
        if (next == null) close() else visit = next
        return true
    }
    // A separate modal window keeps the live session, scroll position and draft composed.
    Dialog(
        onDismissRequest = { back(visit) },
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
                // As on Desktop, keep the page anchored while its contents change.
                Crossfade(
                    targetState = visit.page, modifier = Modifier.widthIn(max = 720.dp).fillMaxSize(),
                    animationSpec = tween(260), label = "settings-page",
                ) { screen ->
                    val source = visit.takeIf { it.page == screen }
                    val pageBack = { back(source) }
                    state.SaveableStateProvider(screen.name) {
                        when (screen) {
                            SettingsPage.THEMES -> ThemesSettingsView(settings, palettes, dark, update, pageBack)
                            else -> SettingsPageScaffold(screen.title, pageBack) {
                                when (screen) {
                                    SettingsPage.ROOT -> rootSections(
                                        ui, settings,
                                        open = { visit = visit.open(source, it) },
                                        reset = { if (visit.owns(source)) confirmReset = true },
                                    )
                                    SettingsPage.APPEARANCE -> appearanceSections(settings, palettes, dark, update) {
                                        visit = visit.open(source, SettingsPage.THEMES)
                                    }
                                    SettingsPage.SESSIONS -> sessionsSections(settings, update)
                                    SettingsPage.CONNECTION -> connectionSections(
                                        ui, disconnect = { close(); client.disconnect() }, forget = { confirmForget = true },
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
            ForgetDialog(client, onForgotten = ::close) { confirmForget = false }
        }
        if (confirmReset) {
            AlertDialog(
                shape = ProteusShape.card,
                onDismissRequest = { confirmReset = false },
                title = { Text("Сбросить настройки?") },
                text = { Text("Оформление и настройки чатов вернутся к исходным значениям. Привязка компьютера сохранится.") },
                confirmButton = {
                    TextButton(shape = ProteusShape.control, onClick = { confirmReset = false; update { MobileSettings() } }) { Text("Сбросить") }
                },
                dismissButton = { TextButton(shape = ProteusShape.control, onClick = { confirmReset = false }) { Text("Отмена") } },
            )
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SettingsPageScaffold(
    title: String,
    back: () -> Boolean,
    aboveList: (@Composable () -> Unit)? = null,
    content: LazyListScope.() -> Unit,
) {
    val focus = LocalFocusManager.current
    Column(Modifier.fillMaxSize().semantics { paneTitle = title }) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(start = 4.dp, end = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = { if (back()) focus.clearFocus() }, shape = ProteusShape.control) {
                Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Назад")
            }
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
    }
    if (ui.paired && ui.phase != Phase.FORGETTING) {
        settingsSection("background", "Связь в фоне", footer =
            "Телефон сохранит связь с ПК после сворачивания. Уведомления о завершении работы и запросах в открытом чате не содержат текста переписки. Может повыситься расход батареи.",
        ) { BackgroundConnectionRow() }
    }
}

private fun LazyListScope.sessionsSections(settings: MobileSettings, update: UpdateMobileSettings) {
    settingsSection("composer", "Ввод") {
        SettingsToggleRow("Отправлять по Enter", settings.returnKeySends) { update { copy(returnKeySends = it) } }
    }
    settingsSection("transcript", "Переписка") {
        SettingsMenuRow("Вызовы инструментов", settings.tools, ToolVisibility.entries, { it.title }) {
            update { copy(tools = it) }
        }
        SettingsDivider()
        SettingsToggleRow("Отметки времени", settings.showTimestamps) { update { copy(showTimestamps = it) } }
        SettingsDivider()
        SettingsToggleRow("Скорость ответа (TPS)", settings.showTps) { update { copy(showTps = it) } }
        SettingsDivider()
        SettingsToggleRow("Модель под ответом", settings.showModel) { update { copy(showModel = it) } }
        SettingsDivider()
        SettingsToggleRow("Автопрокрутка", settings.autoScroll) { update { copy(autoScroll = it) } }
        SettingsDivider()
        SettingsToggleRow("Не гасить экран при ответе", settings.keepScreenOn) { update { copy(keepScreenOn = it) } }
    }
    settingsSection("list", "Список чатов") {
        SettingsToggleRow("Группировать по проектам", settings.groupByProject) { update { copy(groupByProject = it) } }
        SettingsDivider()
        SettingsToggleRow("Значки проектов", settings.showProjectIcons) { update { copy(showProjectIcons = it) } }
    }
}
