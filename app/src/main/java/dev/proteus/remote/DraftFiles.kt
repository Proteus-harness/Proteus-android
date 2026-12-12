package dev.proteus.remote

import java.io.InputStream
import java.util.UUID

internal const val MAX_FILES = 4
internal const val MAX_FILE_BYTES = 5 * 1024 * 1024
internal const val MAX_PHOTOS_BYTES = 5 * 1024 * 1024
private const val MAX_NAME_BYTES = 200

enum class PickKind { FILE, PHOTO, REDUCED }

// Only metadata is published to StateFlow. An occurrence ID, not the name or
// a list index, identifies each removal even when names repeat across pickers.
data class Attachment(val id: String, val name: String, val image: Boolean, val size: Int)

internal class DraftFile(name: String, image: Boolean, val bytes: ByteArray) {
    init {
        if (bytes.size > MAX_FILE_BYTES) throw ServerError("too_large")
        if (bytes.isEmpty() || !name.isAttachmentName() || image && imageFormat(bytes) == null) {
            throw ServerError("invalid")
        }
    }
    val meta = Attachment(UUID.randomUUID().toString(), name, image, bytes.size)
}

internal fun String.isAttachmentName() =
    isNotBlank() && this != "." && this != ".." && length <= MAX_NAME_BYTES &&
        none { it == '/' || it == '\\' || it.isISOControl() || it.category == CharCategory.FORMAT } &&
        encodeToByteArray().size <= MAX_NAME_BYTES

// Match the signatures in proteus-contracts/domain/image.rs. Never trust a
// content provider's MIME type or file suffix to decide what the model sees.
internal fun imageFormat(bytes: ByteArray): String? {
    fun at(start: Int, text: String) = bytes.size >= start + text.length &&
        text.indices.all { (bytes[start + it].toInt() and 255) == text[it].code }
    return when {
        at(0, "\u0089PNG\r\n\u001a\n") -> "png"
        at(0, "\u00ff\u00d8\u00ff") -> "jpg"
        at(0, "GIF87a") || at(0, "GIF89a") -> "gif"
        at(0, "RIFF") && at(8, "WEBP") -> "webp"
        else -> null
    }
}

internal class ImportError(val reason: String) : Exception()
internal fun interface PickedFile {
    // A suggested per-photo share for explicitly compressed JPEG copies.
    fun read(photoBudget: Int): DraftFile
}

internal const val LARGE_PHOTO = "На все фото доступно 5 МиБ. Выберите «Уменьшить фото» или приложите их как файлы до 5 МиБ каждый."
internal const val LARGE_FILE = "Один файл может занимать до 5 МиБ."
internal const val TOO_MANY = "К сообщению можно добавить до четырёх вложений."
internal const val CANNOT_READ = "Не удалось прочитать вложение. Выберите файл ещё раз."

// Declared sizes are optional and can be incorrect. Stop at the first excess
// byte, including for streams that report neither a length nor available data.
internal fun readLimited(input: InputStream, declared: Long?, limit: Int, reason: String): ByteArray {
    if (declared != null && declared > limit) throw ImportError(reason)
    if (limit <= 0) throw ImportError(reason)
    var data = ByteArray(declared?.takeIf { it > 0 }?.toInt() ?: minOf(limit, 32 * 1024))
    var count = 0
    while (true) {
        if (count == data.size) {
            val extra = input.read()
            if (extra == -1) break
            if (count == limit) throw ImportError(reason)
            data = data.copyOf(minOf(limit, maxOf(8192, data.size * 2)))
            data[count++] = extra.toByte()
            continue
        }
        val size = input.read(data, count, minOf(data.size - count, 64 * 1024))
        if (size < 0) break
        if (size == 0) throw ImportError(CANNOT_READ)
        count += size
    }
    if (count == 0) throw ImportError("Пустой файл нельзя прикрепить.")
    return if (count == data.size) data else data.copyOf(count)
}

internal class MessageDraft {
    var text = ""
    var revision = 0L
    var files = emptyList<DraftFile>()
    var unconfirmed = false

    fun clearIfEmpty() {
        if (text.isEmpty() && files.isEmpty()) unconfirmed = false
    }

    fun apply(state: ClientState, loading: Boolean) = state.copy(
        draft = text, attachments = files.map { it.meta },
        importing = loading, unconfirmed = unconfirmed,
    )
}

internal data class Imported(val files: List<DraftFile>, val warning: String?)

internal fun readPicked(
    sources: List<PickedFile>, kind: PickKind, existing: List<DraftFile>, remainingBytes: Int,
): Imported {
    if (sources.size > MAX_FILES - existing.size) return Imported(emptyList(), TOO_MANY)
    val accepted = ArrayList<DraftFile>()
    var warning: String? = null
    var free = remainingBytes
    var photos = MAX_PHOTOS_BYTES - existing.sumOf { if (it.meta.image) it.meta.size else 0 }
    for ((index, source) in sources.withIndex()) {
        if (Thread.currentThread().isInterrupted) return Imported(emptyList(), null)
        val failure = try {
            val budget = if (kind == PickKind.REDUCED) photos / (sources.size - index) else photos
            if (kind != PickKind.FILE && budget <= 0) throw ImportError(LARGE_PHOTO)
            val file = source.read(budget)
            if (file.meta.image != (kind != PickKind.FILE)) throw ImportError(CANNOT_READ)
            if (file.meta.image && file.meta.size > photos) throw ImportError(LARGE_PHOTO)
            if (file.meta.size > free) throw ImportError("Слишком много файлов в черновиках. Уберите часть вложений или отправьте их.")
            accepted += file
            free -= file.meta.size
            if (file.meta.image) photos -= file.meta.size
            null
        } catch (error: ImportError) {
            error.reason
        } catch (_: Exception) {
            CANNOT_READ
        }
        if (failure != null && warning == null) warning = failure
    }
    if (warning != null && sources.size > 1) warning = "Добавлено " + accepted.size + " из " + sources.size + ". " + warning
    return Imported(accepted, warning)
}
