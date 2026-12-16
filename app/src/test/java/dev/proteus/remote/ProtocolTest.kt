package dev.proteus.remote

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.*
import org.junit.Test
import java.io.IOException
import java.net.URLEncoder
import java.security.SecureRandom
import java.util.UUID

internal fun invitation(): String {
    fun randomHex() = ByteArray(32).also(SecureRandom()::nextBytes).joinToString("") { "%02x".format(it) }
    return "proteus://pair?v=1&peer=" + randomHex() + "&code=" + randomHex()
}

class ProtocolTest {
    @Test fun mixedFrameBoundariesDecodeOnlyTheCurrentUtf8Slice() = runTest {
        val text = "до\nстрока 🌎\n\nпосле\n"
        val bytes = text.encodeToByteArray()
        for (split in 1 until bytes.size) {
            val chunks = ArrayDeque(listOf(bytes.copyOfRange(0, split), bytes.copyOfRange(split, bytes.size)))
            val lines = Lines { chunks.removeFirstOrNull() ?: byteArrayOf() }
            for (expected in listOf("до", "строка 🌎", "", "после")) assertEquals(expected, lines.next())
            assertNull(lines.next())
        }
        val broken = ArrayDeque(listOf(byteArrayOf(97, 10, -30), byteArrayOf(-126, 10, 98, 10)))
        val partial = Lines { broken.removeFirstOrNull() ?: byteArrayOf() }
        assertEquals("a", partial.next())
        assertTrue(runCatching { partial.next() }.exceptionOrNull() is ProtocolError)
    }

    @Test
    fun messageMetadataIsOptionalAcrossDesktopVersions() {
        fun parse(extra: String): Message {
            val row = """{"id":"m","role":"tool","text":"run","streaming":false$extra}"""
            return Reply.state(Reply.read(
                """{"type":"state","chat":"t","title":"","run_id":null,"messages":[$row],"requests":[],"truncated":false}"""
            ), "t").messages.single()
        }
        val plain = parse("")
        assertNull(plain.timestampMs)
        assertNull(plain.toolName)
        assertNull(plain.toolStatus)
        assertNull(plain.turn)
        assertEquals(TurnInfo(), parse(""","turn":{}""").turn)
        assertEquals(TurnInfo(24.8, "Orion"), parse(""","turn":{"tps":24.8,"model":"Orion"}""").turn)
        assertEquals(TurnInfo(), parse(""","turn":{"tps":-1,"model":" "}""").turn)
        val step = parse(""","timestamp_ms":1793295600000,"tool_name":"exec","tool_status":"running" """)
        assertEquals(1793295600000L, step.timestampMs)
        assertEquals("exec", step.toolName)
        assertEquals("running", step.toolStatus)
        val nested = parse(""","tool_layout":{"chain":"r","parent":"p","patch":[3,1],"lines":4}""")
        assertEquals(ToolLayout(chain = "r", parent = "p", patch = 3 to 1, lines = 4), nested.toolLayout)
        val watch = UUID(0L, 15L).toString()
        assertEquals(watch, parse(""","tool_layout":{"watch":"$watch"}""").toolLayout?.watch)
        assertThrows(ProtocolError::class.java) { parse(""","tool_layout":{"watch":"invalid"}""") }
    }

    @Test fun toolDetailBelongsToExactlyOneChatWatchAndRow() {
        val watch = UUID(0L, 15L).toString()
        val request = Request.toolDetail("a", watch, "row-5")
        assertEquals(setOf("op", "chat", "watch", "row"), request.keys)
        assertEquals(JsonPrimitive("tool_detail"), request["op"])
        assertEquals(JsonPrimitive("a"), request["chat"])
        assertEquals(JsonPrimitive(watch), request["watch"])
        assertEquals(JsonPrimitive("row-5"), request["row"])
        fun reply(subject: String, output: String) = Reply.read(
            """{"type":"tool_detail","chat":"a","watch":"$watch","row":"row-5",
                "detail":{"subject":"$subject","output":"$output","truncated":true}}"""
        )
        val valid = reply("echo demo", "demo")
        assertEquals(ToolDetail("echo demo", "demo", true), Reply.toolDetail(valid, "a", watch, "row-5"))
        assertThrows(ProtocolError::class.java) { Reply.toolDetail(valid, "b", watch, "row-5") }
        assertThrows(ProtocolError::class.java) { Reply.toolDetail(valid, "a", UUID(0L, 16L).toString(), "row-5") }
        assertThrows(ProtocolError::class.java) { Reply.toolDetail(valid, "a", watch, "row-6") }
        val long = "x".repeat(16_385)
        assertThrows(ProtocolError::class.java) { Reply.toolDetail(reply(long, ""), "a", watch, "row-5") }
        assertThrows(ProtocolError::class.java) { Reply.toolDetail(reply("", long), "a", watch, "row-5") }
    }

    @Test fun folderNamesAreSingleVisibleComponentsWithinCodePointAndUtf8Limits() {
        val invalid = listOf(
            "", " ", " leading", "trailing ", ".", "..", ".hidden", "/tmp", "../sibling",
            "nested/child", "nested\\child", "tab\tname", "nul\u0000name", "x\u202ey", "x\u2069y",
            "a".repeat(129), "я".repeat(128), "😀".repeat(64),
        )
        invalid.forEach { assertFalse(it, validFolderName(it)) }
        assertTrue(validFolderName("Проект 2.0"))
        assertTrue(validFolderName("a".repeat(128)))
        assertTrue(validFolderName("я".repeat(127) + "x"))
        assertTrue(validFolderName("😀" + "a".repeat(127)))
    }

    @Test fun projectCreationRequiresAnAdvertisedCapabilityAndUsesOnlyAnOpaqueParentAndAName() {
        assertFalse(Reply.supportsCreateProject(Reply.read("""{"type":"chats","folders":true}""")))
        assertFalse(Reply.supportsCreateProject(Reply.read("""{"type":"chats","create_project":false}""")))
        assertTrue(Reply.supportsCreateProject(Reply.read("""{"type":"chats","create_project":true}""")))
        val parent = UUID(0L, 42L).toString()
        val response = Reply.read(
            """{"type":"folders","current":null,"truncated":false,
                "folders":[{"id":"$parent","name":"Demo","subtitle":"Projects"}]}"""
        )
        assertEquals(ProjectFolderRef(parent, "Demo", "Projects"), Reply.folders(response, null).folders.single())
        val request = Request.createProject(parent, "Проект 2.0")
        assertEquals(setOf("op", "id", "parent", "name"), request.keys)
        assertEquals(JsonPrimitive("create_project"), request["op"])
        assertEquals(JsonPrimitive(parent), request["parent"])
        assertEquals(JsonPrimitive("Проект 2.0"), request["name"])
        assertEquals(4, UUID.fromString(request.getValue("id").jsonPrimitive.content).version())
        assertNotEquals(request["id"], Request.createProject(parent, "Проект 2.0")["id"])
        assertThrows(IllegalArgumentException::class.java) { Request.createProject("/tmp", "Demo") }
    }

    @Test fun ticketAcceptsExactlyTheSupportedFields() {
        val input = invitation()
        assertNull(PairTicket.parse(input).desktop.relay)
        fun relay(value: String) = "$input&relay=" + URLEncoder.encode(value, "UTF-8")
        for (url in listOf("https://euw1-1.relay.iroh.network./", "https://eu.iroh.link", "https://eu.iroh.computer:443/")) {
            assertTrue(PairTicket.parse(relay(url)).desktop.relay == url)
        }
        val bad = listOf(
            "$input&code=x", "$input&v=1", "$input&other=1", "$input#part", "$input&relay=",
            input.replace("pair?", "pair/?"), input.replace("proteus:", "https:"),
            input.replace("v=1", "v=2"), input.replace("peer=", "peer=A"),
            input.dropLast(1), input.replace("pair?", "user@pair?"), input.replace("code=", "CODE="),
            relay("http://eu.iroh.link/"), relay("https://eu.iroh.network.e.invalid/"),
            relay("https://host.invalid@eu.iroh.link/"), relay("https://eu.iroh.link:9000/"),
            relay("https://eu.iroh.link/a"), relay("https://eu.iroh.link/?a=1"),
            relay("https://127.0.0.1/"), relay("https://fakeiroh.link/"), relay("https://[::1]/"),
        )
        bad.forEach { assertTrue(runCatching { PairTicket.parse(it) }.isFailure) }
    }

    @Test fun mutationIdsAreFreshAndPayloadLimitsCountUtf8Bytes() {
        val full = "я".repeat(MAX_TEXT / 2)
        val one = Request.send("t", full)
        val two = Request.send("t", full)
        val first = UUID.fromString(one.getValue("id").jsonPrimitive.content)
        val second = UUID.fromString(two.getValue("id").jsonPrimitive.content)
        assertNotEquals(first, second)
        assertEquals(4, first.version())
        assertEquals("too_large", assertThrows(ServerError::class.java) { Request.send("t", full + "а") }.code)
        assertEquals("too_large", assertThrows(ServerError::class.java) {
            Request.encode(Request.send("t", "\u0001".repeat(12_000)))
        }.code)
        assertThrows(ServerError::class.java) { Request.send("t", " \n") }
        assertEquals(setOf("op", "id", "chat", "run_id"), Request.cancel("t", "r").keys)
        assertEquals(setOf("op", "id", "chat", "request_id", "approved"), Request.approve("t", "p", true).keys)
        assertEquals(setOf("op", "chat"), Request.watch("t").keys)
        assertEquals(setOf("op", "id"), Request.create().keys)
    }

    @Test fun answerValidatesTheExactPendingQuestions() {
        val one = Question("q", "", "", false, false, listOf(Choice("1", ""), Choice("2", "")))
        val request = Pending.Input("p", "", listOf(one))
        fun send(vararg answers: String) = Request.answer("t", request, mapOf("q" to answers.toList()))
        assertThrows(ServerError::class.java) { send() }
        assertThrows(ServerError::class.java) { send("3") }
        assertThrows(ServerError::class.java) { send("1", "2") }
        assertThrows(ServerError::class.java) { Request.answer("t", request, emptyMap()) }
        assertEquals(JsonPrimitive("2"), send("2").getValue("answers").jsonObject.getValue("q").jsonArray.single())
        val custom = request.copy(questions = listOf(one.copy(multiple = true, other = true)))
        val answers = mapOf("q" to listOf("2", "3"))
        assertEquals(2, Request.answer("t", custom, answers)["answers"]!!.jsonObject["q"]!!.jsonArray.size)
        assertThrows(ServerError::class.java) { Request.answer("t", custom, mapOf("q" to listOf("3", "4"))) }
    }

    @Test fun watchRejectsStaleOrAmbiguousStateAndHidesSecretPrompts() {
        val prompt = """{"id":"p","title":"","kind":"input","questions":[{"is_secret":true}]}"""
        val response = """{"type":"state","chat":"t","title":"","run_id":null,"messages":[],"requests":[$prompt],"truncated":false}"""
        val parsed = Reply.read(response)
        assertTrue(Reply.state(parsed, "t").requests.single() is Pending.OnDesktop)
        assertThrows(ProtocolError::class.java) { Reply.state(parsed, "u") }
        assertThrows(ProtocolError::class.java) { Reply.state(Reply.read(response.replace("null", "\"\"")), "t") }
        assertThrows(ProtocolError::class.java) { Reply.state(Reply.read(response.replace("false", "\"false\"")), "t") }
        assertThrows(ProtocolError::class.java) { Reply.state(Reply.read(response.replace(prompt, "$prompt,$prompt")), "t") }
        val malformed = assertThrows(ProtocolError::class.java) { Reply.read("{") }
        assertNull(malformed.message)
        assertNull(malformed.cause)
        val unauthorized = assertThrows(ServerError::class.java) {
            Reply.read("""{"type":"error","code":"unauthorized","message":"x"}""")
        }
        assertEquals("unauthorized", unauthorized.code)
        assertNull(unauthorized.message)
    }

    @Test fun fragmentedUnicodeAndCombinedFrames() = runTest {
        val first = "🟢"
        val second = "2"
        val bytes = "$first\n$second\n".encodeToByteArray()
        val chunks = ArrayDeque(listOf(bytes.copyOfRange(0, 2), bytes.copyOfRange(2, bytes.size)))
        val lines = Lines { chunks.removeFirstOrNull() ?: byteArrayOf() }
        assertEquals(first, lines.next())
        assertEquals(second, lines.next())
        assertNull(lines.next())
    }

    @Test fun rejectsOverlongMalformedAndTruncatedResponses() = runTest {
        fun source(bytes: ByteArray): Lines {
            var consumed = false
            return Lines { if (consumed) byteArrayOf() else bytes.also { consumed = true } }
        }
        val exact = ByteArray(MAX_LINE + 1) { 'a'.code.toByte() }.also { it[MAX_LINE] = 10 }
        assertEquals(MAX_LINE, source(exact).next()!!.length)
        assertTrue(runCatching { source(ByteArray(MAX_LINE + 1)).next() }.exceptionOrNull() is ProtocolError)
        assertTrue(runCatching { source(byteArrayOf(-1, 10)).next() }.exceptionOrNull() is ProtocolError)
        assertTrue(runCatching { source(byteArrayOf(1)).next() }.exceptionOrNull() is IOException)
        val multiple = "{}\n{}\n".encodeToByteArray()
        assertTrue(runCatching { source(multiple).single() }.exceptionOrNull() is ProtocolError)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test fun heartbeatExtendsWatchButMissingOneDisconnects() = runTest {
        var sent = false
        val lines = Lines {
            if (sent) awaitCancellation()
            kotlinx.coroutines.delay(15_000)
            sent = true
            "{\"type\":\"ping\"}\n".encodeToByteArray()
        }
        assertTrue(runCatching { lines.watch("t") { fail() } }.exceptionOrNull() is IOException)
        assertEquals(50_000, testScheduler.currentTime)
    }
}
