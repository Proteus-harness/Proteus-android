package dev.proteus.remote

import androidx.compose.ui.graphics.toArgb
import org.junit.Assert.*
import org.junit.Test

class MobileSettingsTest {
    @Test
    fun defaultIsDesktopGraphiteAndExplicitChoicesStayIntact() {
        val settings = MobileSettings.read(emptyMap<String, Any>())
        assertEquals(GRAPHITE_ID, settings.theme)
        assertEquals(GRAPHITE_ID, mobileThemes.keys.first())
        assertTrue(settings.mode.resolveIsDark(false))
        assertTrue(settings.mode.resolveIsDark(true))
        assertFalse(settings.returnKeySends)
        assertTrue(settings.autoScroll)
        assertEquals(ToolVisibility.COMPACT, settings.tools)
        fun checkLegacy(name: String, light: Appearance, dark: Appearance = light) {
            val migrated = MobileSettings.read(mapOf("palette" to name))
            fun resolved(systemDark: Boolean) = proteusVariant(migrated.theme, migrated.mode.resolveIsDark(systemDark))
            assertEquals(light, resolved(false))
            assertEquals(dark, resolved(true))
            assertFalse(migrated.values().containsKey("palette"))
            assertEquals(migrated, MobileSettings.read(migrated.values()))
        }
        checkLegacy("GRAPHITE", Appearance.GRAPHITE)
        checkLegacy("SLATE", Appearance.SLATE)
        checkLegacy("LIGHT", Appearance.LIGHT)
        checkLegacy("SYSTEM", Appearance.LIGHT, Appearance.GRAPHITE)
        checkLegacy("missing", Appearance.GRAPHITE)
    }

    @Test
    fun independentSettingsRoundTripAndIgnoreMalformedOrUnknownEntries() {
        val changed = MobileSettings(
            theme = AppTheme.Nord.id,
            mode = AppearanceColorScheme.Dark,
            textScale = TextScale.EXTRA_LARGE,
            widgetSize = WidgetSize.COMPACT,
            corners = Corners.SQUARE,
            showTps = false,
            showModel = false,
            highContrast = true,
            returnKeySends = true,
            autoScroll = false,
            tools = ToolVisibility.HIDDEN,
            groupByProject = false,
            showProjectIcons = false,
            showTimestamps = false,
            keepScreenOn = true,
        )
        assertEquals(changed, MobileSettings.read(changed.values()))
        val edited = changed.values() + mapOf(
            "corners" to -10, "widgetSize" to 2000, "showTps" to 1, "showModel" to "false",
            "theme" to "unknown", "mode" to true, "tools" to "future", "textScale" to -3, "extra" to 52,
        )
        assertEquals(
            changed.copy(
                theme = GRAPHITE_ID, mode = AppearanceColorScheme.Dark,
                tools = ToolVisibility.COMPACT, textScale = TextScale.NORMAL,
                corners = Corners.NORMAL, widgetSize = WidgetSize.NORMAL, showTps = true, showModel = true,
            ),
            MobileSettings.read(edited),
        )
    }

    @Test
    fun everyThemeHasTwoRenderableVariantsAndSearchUnderstandsStableIds() {
        assertEquals(AppTheme.entries.size + 2, mobileThemes.size)
        assertEquals("Tokyo Night", themesMatching("  tOkYonIGht  ").values.single())
        assertEquals(mobileThemes, themesMatching(" "))
        assertEquals("Proteus Slate", themesMatching("proteus-slate").values.single())
        for (theme in AppTheme.entries) {
            assertEquals(theme, ThemePalette.definition(theme).id)
            for (dark in listOf(false, true)) {
                for (contrast in listOf(false, true)) {
                    val colors = OpenCodeColors.resolve(theme, dark, contrast)
                    val scheme = colors.toColorScheme()
                    assertEquals(colors.canvas, scheme.surface)
                    assertNotEquals(scheme.onSurface, scheme.surface)
                    assertNotEquals(scheme.onPrimary, scheme.primary)
                }
            }
        }
        assertEquals(0xff161616.toInt(), OpenCodeColors.resolve(AppTheme.OpenCode, true).canvas.toArgb())
        assertEquals(0xffffffff.toInt(), OpenCodeColors.resolve(AppTheme.OpenCode, false).canvas.toArgb())
    }
}
