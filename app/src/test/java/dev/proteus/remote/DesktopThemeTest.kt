package dev.proteus.remote

import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.util.UUID

class DesktopThemeTest {
    @Test
    fun allMobilePalettesReadDesktopSourcesAndRetainReadableRoles() {
        val palettes = desktopColors(File("../branding/proteus.json").readText())
        assertEquals(3, palettes.size)
        assertEquals(0xff1d1d1d.toInt(), palettes.getValue(Appearance.GRAPHITE).surface.toArgb())
        assertEquals(0xff1c222b.toInt(), palettes.getValue(Appearance.SLATE).surface.toArgb())
        assertEquals(0xffffffff.toInt(), palettes.getValue(Appearance.LIGHT).surface.toArgb())
        palettes.forEach { (name, c) ->
            val foregrounds = listOf(c.onSurface, c.onSurfaceVariant, c.secondary, c.tertiary)
            for (background in listOf(c.surface, c.surfaceContainerLowest, c.surfaceContainerLow)) {
                for (fg in foregrounds) {
                    val a = fg.luminance()
                    val b = background.luminance()
                    assertTrue("Contrast in $name", (maxOf(a,b) + 0.05f) / (minOf(a,b) + 0.05f) >= 4.5f)
                }
            }
        }
        assertEquals(Appearance.GRAPHITE, Appearance.fromSetting("missing"))
        assertEquals(Appearance.GRAPHITE, Appearance.SYSTEM.resolved(true))
        assertEquals(Appearance.LIGHT, Appearance.SYSTEM.resolved(false))
    }

    @Test
    fun opaqueProjectIdentityIsNotDerivedFromTheVisibleFolderName() {
        val one = UUID.randomUUID().toString()
        val two = UUID.randomUUID().toString()
        fun row(id: String, project: String, hue: Int) =
            """{"id":"$id","title":"Hi","workspace":"demo","hue":$hue,"project":"$project","pending":0,"updated_at_ms":0,"running":false}"""
        val reply = """{"type":"chats","chats":[${row("a",one,46)},${row("b",two,315)}]}"""
        val rows = Reply.list(kotlinx.serialization.json.Json.parseToJsonElement(reply).jsonObject)
        assertEquals(listOf(one,two), rows.map { it.project })
        assertEquals(listOf(46,315), rows.map { it.hue })
        val request = Request.create(one)
        assertEquals(setOf("op","id","project"), request.keys)
        assertEquals(one, request.getValue("project").jsonPrimitive.content)
        assertThrows(IllegalArgumentException::class.java) { Request.create("/tmp/demo") }
    }
}
