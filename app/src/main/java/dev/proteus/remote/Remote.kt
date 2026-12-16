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
    // Only a line split over reads needs storage. Decode its written prefix
    // directly, without copying the entire frame into a second byte array.
    private class Fragments : ByteArrayOutputStream() {
        fun decode() = buf.decodeToString(0, count, throwOnInvalidSequence = true)
    }

    private var chunk = byteArrayOf()
    private var offset = 0

    suspend fun next(): String? {
        var line: Fragments? = null
        while (true) {
            if (offset == chunk.size) {
                chunk = read()
                offset = 0
                if (chunk.isEmpty()) {
                    if (line != null) throw IOException()
                    return null
                }
            }
            val start = offset
            while (offset < chunk.size && chunk[offset] != '\n'.code.toByte()) offset++
            val end = offset
            val size = end - start
            if (size > MAX_LINE - (line?.size() ?: 0)) throw ProtocolError()
            if (end == chunk.size && line == null) line = Fragments()
            line?.write(chunk, start, size)
            if (end < chunk.size) {
                offset++
                return try {
                    line?.decode() ?: chunk.decodeToString(start, end, throwOnInvalidSequence = true)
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
