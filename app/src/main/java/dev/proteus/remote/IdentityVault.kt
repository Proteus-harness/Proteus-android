package dev.proteus.remote

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.File
import java.nio.ByteBuffer
import java.security.KeyStore
import java.security.MessageDigest
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

// Only a wrapping key lives in Android Keystore. iroh needs a raw 32-byte seed when it binds.
class IdentityVault(context: Context) : IdentityStore, LastChatStore {
    private val navigation = context.getSharedPreferences("last_chat", Context.MODE_PRIVATE)

    // Avoid storing the Desktop address in plaintext alongside the opaque chat ID.
    private fun preferenceKey(peer: String) = android.util.Base64.encodeToString(
        MessageDigest.getInstance("SHA-256").digest(peer.encodeToByteArray()), android.util.Base64.NO_WRAP,
    )

    override fun lastChat(peer: String) = navigation.getString(preferenceKey(peer), null)

    override fun rememberChat(peer: String, chat: String?) {
        navigation.edit().clear().putString(preferenceKey(peer), chat).apply()
    }

    private val file = AtomicFile(File(context.noBackupFilesDir, "desktop.bin"))
    private val mutex = Mutex()

    private fun keyStore() = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    private fun createKey(): SecretKey {
        val spec = KeyGenParameterSpec.Builder(
            ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        ).setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(spec)
            generateKey()
        }
    }

    override suspend fun save(identity: Identity) = withContext(Dispatchers.IO) {
        mutex.withLock {
            // A new pairing starts clean even if it uses the same Desktop peer.
            navigation.edit().clear().apply()
            val key = keyStore().getKey(ALIAS, null) as? SecretKey ?: createKey()
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.ENCRYPT_MODE, key)
            check(cipher.iv.size == IV_SIZE)
            cipher.updateAAD(ALIAS.encodeToByteArray())
            val relay = identity.desktop.relay.orEmpty().encodeToByteArray()
            val clear = ByteBuffer.allocate(32 + 64 + relay.size)
                .put(identity.secret).put(identity.desktop.peer.encodeToByteArray()).put(relay).array()
            val sealed = try { cipher.doFinal(clear) } finally { clear.fill(0) }

            val out = file.startWrite()
            try {
                out.write(cipher.iv)
                out.write(sealed)
                file.finishWrite(out)
            } catch (error: Exception) {
                file.failWrite(out)
                throw error
            }
        }
    }

    override suspend fun read(): Identity? = withContext(Dispatchers.IO) {
        mutex.withLock {
            if (!file.baseFile.exists()) return@withLock null
            check(file.baseFile.length() in (IV_SIZE + 96 + 16).toLong()..4096L)
            val bytes = file.readFully()
            val key = keyStore().getKey(ALIAS, null) as SecretKey
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, bytes, 0, IV_SIZE))
            cipher.updateAAD(ALIAS.encodeToByteArray())
            val clear = cipher.doFinal(bytes, IV_SIZE, bytes.size - IV_SIZE)
            try {
                val peer = clear.decodeToString(32, 96, throwOnInvalidSequence = true)
                val relay = clear.decodeToString(96, throwOnInvalidSequence = true).ifEmpty { null }
                Identity(Desktop(peer, relay), clear.copyOfRange(0, 32))
            } finally {
                clear.fill(0)
            }
        }
    }

    override suspend fun erase() = withContext(Dispatchers.IO) {
        mutex.withLock {
            // Attempt both even when one of the stores is unavailable.
            try {
                keyStore().deleteEntry(ALIAS)
            } finally {
                navigation.edit().clear().apply()
                file.delete()
                check(!file.baseFile.exists())
            }
        }
    }

    private companion object {
        const val ALIAS = "proteus.remote.identity.v1"
        const val IV_SIZE = 12
        const val TRANSFORMATION = "AES/GCM/NoPadding"
    }
}
