package dev.proteus.remote

import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonObject
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.nio.charset.CharacterCodingException

enum class Route { UNKNOWN, DIRECT, RELAY }

fun interface Connector {
    suspend fun open(identity: Identity): Remote
}

interface Remote {
    suspend fun call(request: JsonObject): JsonObject
    suspend fun callBinary(request: ByteArray): JsonObject
    suspend fun watch(chat: String, onUpdate: suspend (ChatState) -> Unit)
    suspend fun route(): Route
    suspend fun shutdown()
}

// QUIC chunks can split an encoded character or contain multiple complete lines.
internal class Lines(private val read: suspend () -> ByteArray) {
    private var chunk = byteArrayOf()
    private var offset = 0

    suspend fun next(): String? {
        val line = ByteArrayOutputStream()
        while (true) {
            if (offset == chunk.size) {
                chunk = read()
                offset = 0
                if (chunk.isEmpty()) {
                    if (line.size() != 0) throw IOException()
                    return null
                }
            }
            val start = offset
            while (offset < chunk.size && chunk[offset] != '\n'.code.toByte()) offset++
            val size = offset - start
            if (line.size() + size > MAX_LINE) throw ProtocolError()
            line.write(chunk, start, size)
            if (offset < chunk.size) {
                offset++
                return try {
                    line.toByteArray().decodeToString(throwOnInvalidSequence = true)
                } catch (_: CharacterCodingException) {
                    throw ProtocolError()
                }
            }
        }
    }

    suspend fun single(): JsonObject {
        val response = next() ?: throw IOException()
        if (next() != null) throw ProtocolError()
        return Reply.read(response)
    }

    suspend fun watch(chat: String, onUpdate: suspend (ChatState) -> Unit) {
        while (true) {
            // The desktop sends a heartbeat inside 20 s, even if the run is idle.
            val line = withTimeoutOrNull(35_000) { next() } ?: throw IOException()
            val obj = Reply.read(line)
            if (Reply.type(obj) == "ping") continue
            onUpdate(Reply.state(obj, chat))
        }
    }
}
