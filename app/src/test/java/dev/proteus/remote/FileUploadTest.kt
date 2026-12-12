package dev.proteus.remote

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.*
import org.junit.Test
import java.io.ByteArrayInputStream
import java.util.UUID

class FileUploadTest {
    private val png = byteArrayOf(-119, 80, 78, 71, 13, 10, 26, 10)

    @Test fun distinguishesCorePhotoSignaturesFromUntrustedNames() {
        val signatures = listOf(
            png to "png", byteArrayOf(-1, -40, -1) to "jpg",
            "GIF87a".encodeToByteArray() to "gif", "GIF89a".encodeToByteArray() to "gif",
            "RIFF1234WEBP".encodeToByteArray() to "webp",
        )
        for ((signature, format) in signatures) {
            assertEquals(format, imageFormat(signature))
            assertNull(imageFormat(signature.copyOf(signature.size - 1)))
        }
        assertNull(imageFormat("RIFF1234WAVE".encodeToByteArray()))
        assertThrows(ServerError::class.java) { DraftFile("x.jpg", true, byteArrayOf(1)) }
        assertFalse(DraftFile("x.jpg", false, png).meta.image)
    }

    @Test fun binaryFrameHasOneUtf8JsonHeaderAndExactOrderedPayloads() {
        val photo = DraftFile("я.png", true, png)
        val data = byteArrayOf(0, 10, 13, -1)
        val document = DraftFile("я.png", false, data)
        assertNotEquals(photo.meta.id, document.meta.id)
        val text = "я\n😀"
        val frame = Request.sendFiles("a", text, listOf(photo, document))
        val end = frame.indexOf(10.toByte())
        assertTrue(end in 1..MAX_REQUEST)
        val header = Json.parseToJsonElement(frame.decodeToString(0, end, throwOnInvalidSequence = true)).jsonObject
        assertEquals(setOf("op", "id", "chat", "files", "text"), header.keys)
        assertEquals(4, UUID.fromString(header.getValue("id").jsonPrimitive.content).version())
        assertEquals(JsonPrimitive("send_files"), header["op"])
        assertEquals(JsonPrimitive("a"), header["chat"])
        assertEquals(JsonPrimitive(text), header["text"])
        val files = header.getValue("files").jsonArray
        assertEquals(2, files.size)
        assertEquals(Json.parseToJsonElement("""{"name":"я.png","kind":"image","size":8}"""), files[0])
        assertEquals(Json.parseToJsonElement("""{"name":"я.png","kind":"file","size":4}"""), files[1])
        assertArrayEquals(png + data, frame.copyOfRange(end + 1, frame.size))
    }

    @Test fun acceptsFourFullDocumentsButEnforcesTheSeparatePhotoAndHeaderLimits() {
        val full = ByteArray(MAX_FILE_BYTES).also { png.copyInto(it) }
        val docs = List(MAX_FILES) { DraftFile("x", false, full) }
        val frame = Request.sendFiles("a", "", docs)
        assertEquals(20 * 1024 * 1024, frame.size - frame.indexOf(10.toByte()) - 1)
        assertThrows(ServerError::class.java) { Request.sendFiles("a", "", emptyList()) }
        assertThrows(ServerError::class.java) { Request.sendFiles("a", "", docs + docs.first()) }
        assertThrows(ServerError::class.java) { DraftFile("x", false, ByteArray(MAX_FILE_BYTES + 1)) }
        val photos = listOf(DraftFile("x", true, full), DraftFile("y", true, png))
        assertThrows(ServerError::class.java) { Request.sendFiles("a", "", photos) }
        val small = listOf(DraftFile("x", false, png))
        assertThrows(ServerError::class.java) { Request.sendFiles("a", "я".repeat(MAX_TEXT / 2 + 1), small) }
        assertThrows(ServerError::class.java) { Request.sendFiles("a", "\u0001".repeat(12_000), small) }
    }

    @Test fun simpleNamesMustFitTwoHundredUtf8Bytes() {
        assertTrue("я".repeat(100).isAttachmentName())
        for (bad in listOf("", " ", ".", "..", "a/b", "a\\b", "a\n", "a\u0000", "a\u202E", "я".repeat(101))) {
            assertThrows(ServerError::class.java) { DraftFile(bad, false, png) }
        }
        assertThrows(ServerError::class.java) { DraftFile("x", false, byteArrayOf()) }
    }

    @Test fun streamsWithoutReliableSizesStopAfterOneExcessByte() {
        for (declared in listOf(null, 0L, 1L, 8L, -1L)) {
            assertArrayEquals(png, readLimited(ByteArrayInputStream(png), declared, 8, LARGE_FILE))
            val tooBig = ByteArrayInputStream(png + png)
            val error = assertThrows(ImportError::class.java) { readLimited(tooBig, declared, 8, LARGE_FILE) }
            assertEquals(LARGE_FILE, error.reason)
            assertEquals(7, tooBig.available())
        }
        val oversized = ByteArrayInputStream(png)
        assertThrows(ImportError::class.java) { readLimited(oversized, 9, 8, LARGE_FILE) }
        assertEquals(8, oversized.available())
        assertThrows(ImportError::class.java) { readLimited(ByteArrayInputStream(byteArrayOf()), null, 8, LARGE_FILE) }
    }

    @Test fun photoBatchesRespectRemainingSpaceAndKeepReadableFiles() {
        val existing = DraftFile("x", true, ByteArray(MAX_PHOTOS_BYTES - png.size).also { png.copyInto(it) })
        val photo = PickedFile { DraftFile("y", true, png) }
        val result = readPicked(listOf(photo, photo), PickKind.PHOTO, listOf(existing), 100)
        assertEquals(1, result.files.size)
        assertTrue(result.warning!!.contains(LARGE_PHOTO))
        val budgets = mutableListOf<Int>()
        val reduced = PickedFile { budgets += it; DraftFile("x", true, png) }
        readPicked(listOf(reduced, reduced), PickKind.REDUCED, emptyList(), 100)
        assertEquals(listOf(MAX_PHOTOS_BYTES / 2, MAX_PHOTOS_BYTES - png.size), budgets)
        assertTrue(readPicked(listOf(photo), PickKind.PHOTO, emptyList(), 7).files.isEmpty())
        assertTrue(readPicked(listOf(photo), PickKind.FILE, emptyList(), 100).files.isEmpty())
    }

    @Test fun chatOptionsRoundTripOpaqueValuesAndRejectAmbiguousOrForeignData() {
        val field = """{"id":"reasoning_effort","name":"Усилие","value":"","options":[{"name":"Авто","value":"","description":null},{"name":"Высокое","value":"v:2","description":"+"}]}"""
        fun parse(rows: String, chat: String = "a") =
            Reply.options(Reply.read("""{"type":"options","chat":"a","settings":[$rows]}"""), chat)
        val setting = parse(field).single()
        assertEquals("Авто", setting.selectedName)
        assertNull(setting.options.first().description)
        assertEquals("+", setting.options.last().description)
        assertEquals(setOf("op", "chat"), Request.options("a").keys)
        val change = Request.setOption("a", setting.id, setting.options.last().value)
        assertEquals(setOf("op", "id", "chat", "setting", "value"), change.keys)
        assertEquals(JsonPrimitive("set_option"), change["op"])
        assertEquals(JsonPrimitive("v:2"), change["value"])
        assertEquals(4, UUID.fromString(change.getValue("id").jsonPrimitive.content).version())
        assertThrows(ServerError::class.java) { Request.setOption("a", "other", "unknown") }
        assertThrows(ProtocolError::class.java) { parse(field, "b") }
        assertThrows(ProtocolError::class.java) { parse("$field,$field") }
        assertThrows(ProtocolError::class.java) { parse(field.replace("v:2", "")) }
        assertThrows(ProtocolError::class.java) { parse(field.replace("reasoning_effort", "other")) }
        val error = assertThrows(ProtocolError::class.java) { parse(field.replace("null", "4")) }
        assertNull(error.message)
        assertNull(error.cause)
    }
}
