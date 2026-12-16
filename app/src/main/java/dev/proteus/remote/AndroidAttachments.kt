package dev.proteus.remote

import android.content.ContentResolver
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.ImageDecoder
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.core.graphics.createBitmap
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import kotlin.math.roundToInt

// Both contracts grant access only to the selected content URIs. Read once
// into the in-memory draft. Never persist URIs, permissions or a device path.
@Composable
internal fun attachmentPicker(client: ClientSession, visit: Long): (PickKind) -> Unit {
    // Keep the full-screen preview outside lazy chips and transient pickers.
    // The same attachment may be visible in both the strip and the menu.
    DraftPhotoViewer(client)
    val resolver = LocalContext.current.applicationContext.contentResolver
    fun complete(kind: PickKind, uris: List<Uri>) {
        // A system fallback to ACTION_OPEN_DOCUMENT can ignore the picker limit.
        val sources = uris.take(MAX_FILES + 1).map { uri ->
            PickedFile { budget -> resolver.readSelection(uri, kind, budget) }
        }
        client.picked(visit, kind, sources)
    }
    val documents = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) {
        complete(PickKind.FILE, it)
    }
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(MAX_FILES)) {
        complete(PickKind.PHOTO, it)
    }
    val reduced = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(MAX_FILES)) {
        complete(PickKind.REDUCED, it)
    }
    return { kind ->
        if (client.beginPick(visit, kind)) {
            try {
                when (kind) {
                    PickKind.FILE -> documents.launch(arrayOf("*/*"))
                    PickKind.PHOTO -> photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                    PickKind.REDUCED -> reduced.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                }
            } catch (_: RuntimeException) {
                client.picked(visit, kind, emptyList())
                client.notice("Не удалось открыть системный выбор. Попробуйте ещё раз.")
            }
        }
    }
}

private fun ContentResolver.readSelection(uri: Uri, kind: PickKind, budget: Int): DraftFile {
    if (uri.scheme != ContentResolver.SCHEME_CONTENT) throw ImportError(CANNOT_READ)
    var name: String? = null
    var size: Long? = null
    try {
        val columns = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        query(uri, columns, null, null, null)?.use { rows ->
            if (rows.moveToFirst()) {
                val title = rows.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                val length = rows.getColumnIndex(OpenableColumns.SIZE)
                if (title >= 0) name = rows.getString(title)?.trim()?.takeIf { it.isAttachmentName() }
                if (length >= 0 && !rows.isNull(length)) size = rows.getLong(length)
            }
        }
    } catch (_: RuntimeException) {
        // Some picker providers offer only a stream. Enforce the limit there.
    }
    if (kind == PickKind.REDUCED) {
        val stem = name?.substringBeforeLast('.') ?: "Фото"
        val filename = "$stem.jpg".takeIf { it.isAttachmentName() } ?: "Фото.jpg"
        return DraftFile(filename, true, jpegCopy(ImageDecoder.createSource(this, uri), budget))
    }
    val photo = kind == PickKind.PHOTO
    val limit = if (photo) budget else MAX_FILE_BYTES
    val reason = if (photo) LARGE_PHOTO else LARGE_FILE
    if ((size ?: 0) > limit) throw ImportError(reason)
    val bytes = openInputStream(uri)?.use { readLimited(it, size, limit, reason) } ?: throw ImportError(CANNOT_READ)
    val fallback = if (photo) {
        val format = imageFormat(bytes)
            ?: throw ImportError("Выберите PNG, JPEG, GIF или WebP. Другие фото можно уменьшить или приложить как файл.")
        "Фото.$format"
    } else "Вложение"
    return DraftFile(name ?: fallback, photo, bytes)
}

// ImageDecoder reads EXIF rotation and downsamples before allocating the
// display bitmap. An animated source supplies a static preview only.
private fun decode(source: ImageDecoder.Source, edge: Int): Bitmap =
    ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
        val width = info.size.width
        val height = info.size.height
        if (width <= 0 || height <= 0 || width.toLong() * height > 200_000_000) {
            throw ImportError("Слишком большое разрешение фотографии.")
        }
        val scale = edge.toDouble() / maxOf(width, height)
        if (scale < 1.0) {
            decoder.setTargetSize(maxOf(1, (width * scale).roundToInt()), maxOf(1, (height * scale).roundToInt()))
        }
        decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
    }

internal fun thumbnail(bytes: ByteArray): ImageBitmap? = try {
    decode(ImageDecoder.createSource(ByteBuffer.wrap(bytes)), 160).asImageBitmap()
} catch (_: Exception) {
    null
}

internal fun displayPhoto(bytes: ByteArray): Bitmap {
    if (bytes.size !in 1..MAX_FILE_BYTES || imageFormat(bytes) == null) throw ImportError(CANNOT_READ)
    return decode(ImageDecoder.createSource(ByteBuffer.wrap(bytes)), 1600)
}

private fun jpegCopy(source: ImageDecoder.Source, budget: Int): ByteArray {
    val decoded = decode(source, 1600)
    val bitmap = if (!decoded.hasAlpha()) decoded else {
        val opaque = createBitmap(decoded.width, decoded.height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(opaque)
        canvas.drawColor(android.graphics.Color.WHITE)
        canvas.drawBitmap(decoded, 0f, 0f, null)
        decoded.recycle()
        opaque
    }
    try {
        return encodePhoto(bitmap, budget)
    } finally {
        bitmap.recycle()
    }
}

internal fun encodePhoto(bitmap: Bitmap, budget: Int): ByteArray {
    val buffer = ByteArrayOutputStream()
    for (quality in intArrayOf(88, 72, 55, 40)) {
        buffer.reset()
        if (bitmap.compress(Bitmap.CompressFormat.JPEG, quality, buffer) && buffer.size() in 1..budget) {
            return buffer.toByteArray()
        }
    }
    throw ImportError("Копия не помещается в 5 МиБ вместе с остальными фото. Уберите одно из них.")
}
