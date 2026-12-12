package dev.proteus.remote

import android.graphics.Bitmap
import android.graphics.Canvas as NativeCanvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.core.graphics.createBitmap

// Use one renderer for display and JPEG output. All paths are built once
// per completed drawing, only the live, uncommitted stroke changes on drag.
private class PhotoPainting(private val photo: Bitmap, marks: List<PhotoStroke>) {
    private val bounds = Rect(0, 0, photo.width, photo.height)
    private val imagePaint = Paint(Paint.FILTER_BITMAP_FLAG)
    private val linePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeJoin = Paint.Join.ROUND
        strokeCap = Paint.Cap.ROUND
    }
    private val live = Path()
    private val paths = marks.map { it to path(Path(), it.points) }

    private fun path(path: Path, points: List<PhotoPoint>): Path {
        path.rewind()
        for ((index, point) in points.withIndex()) {
            val x = point.x * photo.width
            val y = point.y * photo.height
            if (index == 0) path.moveTo(x, y) else path.lineTo(x, y)
        }
        return path
    }

    private fun stroke(canvas: NativeCanvas, mark: PhotoStroke, path: Path) {
        linePaint.color = mark.pen.argb
        linePaint.strokeWidth = maxOf(1f, mark.width * maxOf(photo.width, photo.height))
        val dot = mark.points.singleOrNull()
        if (dot == null) canvas.drawPath(path, linePaint)
        else canvas.drawPoint(dot.x * photo.width, dot.y * photo.height, linePaint)
    }

    fun draw(canvas: NativeCanvas, frame: PhotoFrame, active: PhotoStroke? = null, marking: Boolean = false) {
        val layer = canvas.save()
        try {
            canvas.translate(frame.left, frame.top)
            canvas.scale(frame.width / photo.width, frame.height / photo.height)
            canvas.clipRect(bounds)
            if (marking && photo.hasAlpha()) canvas.drawColor(android.graphics.Color.WHITE)
            canvas.drawBitmap(photo, null, bounds, imagePaint)
            for ((mark, path) in paths) stroke(canvas, mark, path)
            if (active != null) stroke(canvas, active, path(live, active.points))
        } finally {
            canvas.restoreToCount(layer)
        }
    }
}

internal fun markedJpeg(photo: Bitmap, marks: List<PhotoStroke>, budget: Int): ByteArray {
    if (budget <= 0 || marks.isEmpty()) throw ImportError(LARGE_PHOTO)
    val copy = createBitmap(photo.width, photo.height, Bitmap.Config.ARGB_8888)
    try {
        copy.eraseColor(android.graphics.Color.WHITE)
        val full = PhotoFrame(0f, 0f, copy.width.toFloat(), copy.height.toFloat())
        PhotoPainting(photo, marks).draw(NativeCanvas(copy), full)
        return encodePhoto(copy, budget)
    } finally {
        copy.recycle()
    }
}

@Composable
internal fun PhotoCanvas(
    photo: Bitmap, view: PhotoView, artwork: PhotoMarkup, enabled: Boolean,
    onView: (PhotoView) -> Unit, onMark: (PhotoStroke) -> Unit, onLimit: () -> Unit, modifier: Modifier,
) {
    var size by remember(photo) { mutableStateOf(IntSize.Zero) }
    val viewport = remember(size, photo) {
        if (size.width <= 0 || size.height <= 0) null
        else PhotoViewport(size.width, size.height, photo.width, photo.height)
    }
    val painting = remember(photo, artwork.marks) { PhotoPainting(photo, artwork.marks) }
    val samples = remember(photo, viewport) { mutableStateListOf<PhotoPoint>() }
    val latestView by rememberUpdatedState(view)
    val changeView by rememberUpdatedState(onView)
    val finishMark by rememberUpdatedState(onMark)
    val limitReached by rememberUpdatedState(onLimit)
    val input = if (!enabled || viewport == null) Modifier else Modifier.pointerInput(viewport, artwork) {
        val brushPixels = 3.5.dp.toPx()
        var tapAt = -1L
        var tapPoint = Offset.Zero
        val slop = viewConfiguration.touchSlop
        val maxDoubleTapDistance = 48.dp.toPx()
        awaitEachGesture {
            val down = awaitFirstDown()
            down.consume()
            var position = latestView
            val frame = viewport.frame(position)
            var pan = !artwork.marking
            var tap = pan && frame.point(down.position.x, down.position.y) != null
            val trace = if (pan) null else PhotoTrace(frame, artwork.remaining, samples).also {
                it.sample(down.position.x, down.position.y)
            }
            try {
                while (true) {
                    val event = awaitPointerEvent()
                    if (event.changes.any { it.isConsumed }) break
                    val fingers = event.changes.count { it.pressed }
                    val pointer = event.changes.firstOrNull { it.id == down.id }
                    if (fingers > 1 || event.changes.size > 1) {
                        trace?.cancel()
                        pan = true
                        tap = false
                    }
                    if (pointer == null || (pointer.position - down.position).getDistance() > slop) tap = false
                    if (pan && !tap && fingers > 0) {
                        val anchor = event.calculateCentroid(useCurrent = false)
                        val delta = event.calculatePan()
                        if (anchor != Offset.Unspecified) {
                            position = viewport.transform(
                                position, anchor.x, anchor.y, delta.x, delta.y, event.calculateZoom(),
                            )
                            changeView(position)
                        }
                    } else if (!pan && pointer != null) {
                        trace?.sample(pointer.position.x, pointer.position.y)
                    }
                    event.changes.forEach { it.consume() }
                    if (fingers != 0) continue

                    if (!pan && trace != null) {
                        if (trace.overflow) limitReached()
                        else trace.finish(artwork.pen, brushPixels)?.let(finishMark)
                    } else if (tap && pointer != null && pointer.uptimeMillis - down.uptimeMillis < viewConfiguration.longPressTimeoutMillis) {
                        val interval = down.uptimeMillis - tapAt
                        val doubleTap = tapAt >= 0 && interval in
                            viewConfiguration.doubleTapMinTimeMillis..viewConfiguration.doubleTapTimeoutMillis &&
                            (tapPoint - down.position).getDistance() <= maxDoubleTapDistance
                        if (doubleTap) {
                            changeView(viewport.toggle(position, down.position.x, down.position.y))
                            tapAt = -1L
                        } else {
                            tapAt = pointer.uptimeMillis
                            tapPoint = down.position
                        }
                    } else tapAt = -1L
                    break
                }
            } finally {
                // A cancelled gesture must never become a permanent mark.
                samples.clear()
            }
        }
    }
    Canvas(modifier.onSizeChanged { size = it }.then(input)) {
        val frame = viewport?.frame(view) ?: return@Canvas
        val active = if (samples.isEmpty()) null else PhotoStroke(artwork.pen, frame.brush(3.5.dp.toPx()), samples)
        drawIntoCanvas { painting.draw(it.nativeCanvas, frame, active, artwork.marking) }
    }
}
