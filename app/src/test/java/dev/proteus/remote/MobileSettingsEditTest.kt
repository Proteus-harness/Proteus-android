package dev.proteus.remote

import android.content.SharedPreferences
import java.lang.reflect.Proxy
import org.junit.Assert.*
import org.junit.Test

class MobileSettingsEditTest {
    private class Preferences(initial: Map<String, Any> = emptyMap()) {
        private val values = initial.toMutableMap()
        var saves = 0
            private set
        var failure = false
        private inline fun <reified T> proxy(noinline invoke: (Any, String, List<Any?>) -> Any?): T =
            T::class.java.cast(Proxy.newProxyInstance(T::class.java.classLoader, arrayOf(T::class.java)) { self, method, args ->
                invoke(self, method.name, args?.asList().orEmpty())
            })

        private fun editor(): SharedPreferences.Editor {
            val changes = mutableMapOf<String, Any?>()
            return proxy { self, method, args ->
                when (method) {
                    "putString", "putBoolean", "putInt" -> self.also { changes[args[0] as String] = args[1] }
                    "remove" -> self.also { changes[args[0] as String] = null }
                    "apply" -> {
                        check(!failure)
                        for ((key, value) in changes) if (value == null) values.remove(key) else values[key] = value
                        saves++
                        null
                    }
                    else -> error(method)
                }
            }
        }

        val preferences: SharedPreferences = proxy { _, name, _ ->
            when (name) {
                "getAll" -> values.toMap()
                "edit" -> editor()
                else -> error(name)
            }
        }
        val store = MobileSettingsStore(preferences)
    }

    @Test fun delayedSettingsEditsKeepChangesFromOtherRows() {
        val callbacks: Map<String, MobileSettings.() -> MobileSettings> = mapOf(
            "theme" to { copy(theme = SLATE_ID) },
            "mode" to { copy(mode = AppearanceColorScheme.System) },
            "textScale" to { copy(textScale = TextScale.LARGE) },
            "widgetSize" to { copy(widgetSize = WidgetSize.EXTRA_LARGE) },
            "corners" to { copy(corners = Corners.ROUND) },
            "showTps" to { copy(showTps = false) },
            "showModel" to { copy(showModel = false) },
            "highContrast" to { copy(highContrast = true) },
            "returnKeySends" to { copy(returnKeySends = true) },
            "autoScroll" to { copy(autoScroll = false) },
            "tools" to { copy(tools = ToolVisibility.EXPANDED) },
            "groupByProject" to { copy(groupByProject = false) },
            "showProjectIcons" to { copy(showProjectIcons = false) },
            "showTimestamps" to { copy(showTimestamps = false) },
            "keepScreenOn" to { copy(keepScreenOn = true) },
        )
        for ((first, a) in callbacks) for ((second, b) in callbacks) {
            val p = Preferences()
            val initial = p.store.read()
            var latest = initial
            val update: UpdateMobileSettings = { edit -> latest = p.store.applyEdit(latest, edit) }
            val delayedFirst = { update(a) }
            val delayedSecond = { update(b) }
            delayedFirst()
            delayedSecond()
            val changed = latest.values().filter { (key, value) -> value != initial.values()[key] }.keys
            assertEquals("$first -> $second", setOf(first, second), changed)
            assertEquals(latest, p.store.read())
            assertEquals(if (first == second) 1 else 2, p.saves)
        }
    }

    @Test fun noOpAndFailedSaveDoNotReplaceSettingsAndResetRemainsExplicit() {
        val p = Preferences(mapOf("palette" to "SYSTEM", "unrelated" to 17))
        var current = p.store.read()
        assertEquals(AppearanceColorScheme.System, current.mode)
        val before = current
        val update: UpdateMobileSettings = { edit -> current = p.store.applyEdit(current, edit) }
        update { copy() }
        assertSame(before, current)
        assertEquals("SYSTEM", p.preferences.all["palette"])
        assertEquals(0, p.saves)
        p.failure = true
        assertThrows(IllegalStateException::class.java) { update { copy(highContrast = true) } }
        assertSame(before, current)
        assertEquals(before, p.store.read())
        assertEquals(0, p.saves)
        p.failure = false
        update { copy(highContrast = true) }
        assertTrue(current.highContrast)
        assertEquals(before.mode, current.mode)
        assertFalse("palette" in p.preferences.all)
        update { MobileSettings() }
        assertEquals(MobileSettings(), current)
        assertEquals(current, p.store.read())
        assertEquals(17, p.preferences.all["unrelated"])
        assertEquals(2, p.saves)
        update { MobileSettings() }
        assertEquals(2, p.saves)
    }
}
