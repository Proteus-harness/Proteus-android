package dev.proteus.remote

// Values that survive a resize are relative to the upright image. No window
// coordinates, pixel buffers, source URI or paths are saved in instance state.
internal data class PhotoPoint(val x: Float, val y: Float) {
    val inside get() = x in 0f..1f && y in 0f..1f
}

internal data class PhotoView(val zoom: Float = 1f, val centerX: Float = .5f, val centerY: Float = .5f)

internal data class PhotoFrame(val left: Float, val top: Float, val width: Float, val height: Float) {
    fun point(x: Float, y: Float): PhotoPoint? =
        PhotoPoint((x - left) / width, (y - top) / height).takeIf { it.inside }

    fun brush(screenPixels: Float): Float =
        (screenPixels / maxOf(width, height)).coerceIn(.0005f, .05f)
}

internal class PhotoViewport(
    private val width: Int, private val height: Int, imageWidth: Int, imageHeight: Int,
) {
    init { require(minOf(width, height, imageWidth, imageHeight) > 0) }
    private val fit = minOf(width.toDouble() / imageWidth, height.toDouble() / imageHeight)
    private val fitWidth = (imageWidth * fit).toFloat()
    private val fitHeight = (imageHeight * fit).toFloat()

    // Center the short axis. On a longer axis the nearest edge can be panned
    // to the window boundary, but never beyond it.
    private fun center(value: Float, window: Int, length: Float): Float {
        val margin = (window * .5f / length).coerceAtMost(.5f)
        return value.coerceIn(margin, 1f - margin)
    }

    fun frame(view: PhotoView): PhotoFrame {
        val w = fitWidth * view.zoom
        val h = fitHeight * view.zoom
        return PhotoFrame(
            width * .5f - center(view.centerX, width, w) * w,
            height * .5f - center(view.centerY, height, h) * h,
            w, h,
        )
    }

    fun transform(
        view: PhotoView, focusX: Float, focusY: Float, deltaX: Float, deltaY: Float, factor: Float,
    ): PhotoView {
        if (factor <= 0f || !factor.isFinite() || !focusX.isFinite() || !focusY.isFinite() ||
            !deltaX.isFinite() || !deltaY.isFinite()
        ) return view
        val next = (view.zoom * factor).coerceIn(1f, 8f)
        if (next == 1f) return PhotoView()
        val old = frame(view)
        val w = fitWidth * next
        val h = fitHeight * next
        // Keep the image point under the previous centroid beneath the new one.
        val x = (focusX - old.left) / old.width + (width * .5f - focusX - deltaX) / w
        val y = (focusY - old.top) / old.height + (height * .5f - focusY - deltaY) / h
        if (!x.isFinite() || !y.isFinite()) return view
        return PhotoView(next, center(x, width, w), center(y, height, h))
    }

    fun toggle(view: PhotoView, x: Float, y: Float) =
        if (view.zoom > 1f) PhotoView() else transform(view, x, y, width * .5f - x, height * .5f - y, 3f)
}

internal enum class PhotoInk(val title: String, val argb: Int) {
    CORAL("Красный", 0xffff504f.toInt()),
    GOLD("Жёлтый", 0xffffd041.toInt()),
    MINT("Зелёный", 0xff36d695.toInt()),
    BLUE("Синий", 0xff397cff.toInt()),
    WHITE("Белый", 0xffffffff.toInt()),
    BLACK("Чёрный", 0xff000000.toInt()),
}

internal data class PhotoStroke(val pen: PhotoInk, val width: Float, val points: List<PhotoPoint>)

// A second finger abandons the uncommitted line. Crossing an image edge
// ends sampling so re-entering it cannot draw a line across the entire image.
internal class PhotoTrace(
    private val frame: PhotoFrame, private val remaining: Int, private val samples: MutableList<PhotoPoint>,
) {
    private var stopped = false
    var overflow = false
        private set

    fun sample(x: Float, y: Float) {
        if (stopped) return
        val next = frame.point(x, y)
        if (next == null) {
            stopped = true
            return
        }
        samples.lastOrNull()?.let { previous ->
            val dx = (next.x - previous.x) * frame.width
            val dy = (next.y - previous.y) * frame.height
            if (dx * dx + dy * dy < 1f) return
        }
        if (samples.size >= remaining) {
            cancel()
            overflow = true
        } else samples += next
    }

    fun cancel() {
        samples.clear()
        stopped = true
        overflow = false
    }

    fun finish(pen: PhotoInk, screenPixels: Float) =
        if (samples.isEmpty()) null else PhotoStroke(pen, frame.brush(screenPixels), samples.toList())
}

internal const val MAX_MARKS = 128
internal const val MAX_MARK_POINTS = 16_384
internal const val MARK_LIMIT = "Достигнут предел пометок. Отмените последний штрих или примените изменения."

internal data class PhotoMarkup(
    val marking: Boolean = false, val pen: PhotoInk = PhotoInk.CORAL, val marks: List<PhotoStroke> = emptyList(),
) {
    val remaining get() = if (marks.size == MAX_MARKS) 0 else MAX_MARK_POINTS - marks.sumOf { it.points.size }

    fun append(mark: PhotoStroke): PhotoMarkup {
        if (mark.points.size !in 1..remaining || mark.points.any { !it.inside } ||
            mark.width !in 0.0005f..0.05f
        ) return this
        return copy(marks = marks + mark)
    }

    fun undo() = copy(marks = marks.dropLast(1))
    fun clear() = copy(marks = emptyList())
}

// Lives only with the current draft in the Activity's ViewModel, including
// across rotations. The original file stays untouched until an explicit Apply.
internal class DraftPhotoEditor(val image: Attachment) {
    var artwork = PhotoMarkup()
    var view = PhotoView()
}

internal fun markedName(original: String): String {
    val suffix = "-пометки"
    val stem = original.substringBeforeLast('.').removeSuffix(suffix)
    return "$stem$suffix.jpg".takeIf { stem.isNotBlank() && it.isAttachmentName() } ?: "Фото-пометки.jpg"
}

internal fun photoBudget(image: Attachment, attachments: List<Attachment>, freeBytes: Int): Int {
    if (!image.image || image !in attachments) return 0
    val remaining = MAX_PHOTOS_BYTES - attachments.sumOf { if (it.image && it.id != image.id) it.size else 0 }
    return minOf(MAX_FILE_BYTES, remaining, image.size + freeBytes.coerceIn(0, MAX_FILE_BYTES)).coerceAtLeast(0)
}
