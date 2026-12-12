package dev.proteus.remote

import java.net.URI
import java.net.URLDecoder

private val hexKey = Regex("[0-9a-f]{64}")
private val relayZones = listOf(".iroh.network", ".iroh.link", ".iroh.computer")

class Desktop(val peer: String, val relay: String?) {
    init {
        require(hexKey.matches(peer))
        relay?.let {
            val uri = URI(it)
            val host = requireNotNull(uri.host).removeSuffix(".").lowercase()
            require(uri.scheme == "https" && uri.port in listOf(-1, 443))
            require(uri.rawUserInfo == null && uri.rawQuery == null && uri.rawFragment == null)
            require(uri.rawPath.isEmpty() || uri.rawPath == "/")
            require(relayZones.any { zone -> host.endsWith(zone) })
        }
    }
}

// Deliberately no generated toString() for a ticket or a local identity.
class PairTicket(val desktop: Desktop, val code: String) {
    companion object {
        fun parse(text: String): PairTicket {
            require(text.length <= 2048)
            val url = URI(text.trim())
            require(url.scheme == "proteus" && url.rawAuthority == "pair")
            require(url.rawPath.isEmpty() && url.rawFragment == null)
            val values = mutableMapOf<String, String>()
            for (pair in requireNotNull(url.rawQuery).split('&')) {
                val key = pair.substringBefore('=')
                val value = pair.substringAfter('=', "")
                require(key in setOf("v", "peer", "code", "relay") && key !in values)
                require(value.isNotEmpty())
                values[key] = if (key == "relay") URLDecoder.decode(value, "UTF-8") else value
            }
            require(values["v"] == "1")
            val code = values.getValue("code")
            require(hexKey.matches(code))
            return PairTicket(Desktop(values.getValue("peer"), values["relay"]), code)
        }
    }
}

class Identity(val desktop: Desktop, val secret: ByteArray) {
    init { require(secret.size == 32) }
}

interface IdentityStore {
    suspend fun read(): Identity?
    suspend fun save(identity: Identity)
    suspend fun erase()
}
