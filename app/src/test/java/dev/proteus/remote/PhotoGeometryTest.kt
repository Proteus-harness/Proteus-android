package dev.proteus.remote

import org.junit.Assert.*
import org.junit.Test

class PhotoGeometryTest {
    @Test fun fitsBothAxesAndIgnoresTheLetterboxOnNarrowWindows() {
        val portrait = PhotoViewport(240, 520, 1600, 800)
        val fitted = portrait.frame(PhotoView())
        assertEquals(PhotoFrame(0f, 200f, 240f, 120f), fitted)
        assertNull(fitted.point(100f, 199f))
        assertNull(fitted.point(-1f, 220f))
        assertEquals(PhotoPoint(0f, 0f), fitted.point(0f, 200f))
        assertEquals(PhotoPoint(1f, 1f), fitted.point(240f, 320f))
        assertEquals(PhotoPoint(.5f, .5f), fitted.point(120f, 260f))
        assertEquals(PhotoFrame(200f, 0f, 120f, 240f), PhotoViewport(520, 240, 800, 1600).frame(PhotoView()))
        assertThrows(IllegalArgumentException::class.java) { PhotoViewport(240, 0, 10, 10) }
    }

    @Test fun pinchKeepsTheSamePhotoPointUnderTheMovingCentroid() {
        val screen = PhotoViewport(320, 320, 1600, 1600)
        val before = screen.frame(PhotoView()).point(190f, 112f)!!
        val changed = screen.transform(PhotoView(), 190f, 112f, 9f, 15f, 2.5f)
        val after = screen.frame(changed).point(199f, 127f)!!
        assertEquals(before.x, after.x, .00001f)
        assertEquals(before.y, after.y, .00001f)
        val zoomed = screen.toggle(PhotoView(), 120f, 190f)
        assertEquals(PhotoPoint(.375f, .59375f), screen.frame(zoomed).point(160f, 160f))
        assertEquals(PhotoView(), screen.toggle(zoomed, 30f, 0f))
    }

    @Test fun clampPanAndZoomAndRetainTheCropAfterRotation() {
        val screen = PhotoViewport(300, 600, 400, 400)
        val zoomed = screen.transform(PhotoView(), 150f, 300f, 0f, 0f, 100f)
        assertEquals(8f, zoomed.zoom)
        val one = screen.transform(zoomed, 150f, 300f, 10000f, -10000f, 1f)
        val edge = screen.frame(one)
        assertEquals(0f, edge.left, .001f)
        assertEquals(600f, edge.top + edge.height, .001f)
        assertEquals(zoomed, screen.transform(zoomed, Float.NaN, 0f, 0f, 0f, 1f))
        assertEquals(zoomed, screen.transform(zoomed, 0f, 0f, 0f, 0f, Float.POSITIVE_INFINITY))
        assertEquals(PhotoView(), screen.transform(zoomed, 0f, 0f, 0f, 0f, .01f))
        val view = PhotoView(5f, .3f, .6f)
        val portrait = screen.frame(view).point(150f, 300f)!!
        val landscape = PhotoViewport(600, 300, 400, 400).frame(view).point(300f, 150f)!!
        assertEquals(portrait.x, landscape.x, .00001f)
        assertEquals(portrait.y, landscape.y, .00001f)
    }

    @Test fun unfinishedOrMultitouchStrokesAreNeverCommitted() {
        val frame = PhotoFrame(5f, 20f, 100f, 200f)
        val canceled = PhotoTrace(frame, 10, mutableListOf())
        canceled.sample(20f, 80f)
        canceled.cancel()
        canceled.sample(27f, 81f)
        assertNull(canceled.finish(PhotoInk.CORAL, 8f))
        val line = PhotoTrace(frame, 10, mutableListOf())
        line.sample(55f, 120f)
        line.sample(55.1f, 120.1f)
        line.sample(80f, 170f)
        line.sample(100f, 230f)
        line.sample(56f, 121f)
        val mark = line.finish(PhotoInk.MINT, 4f)!!
        assertEquals(.02f, mark.width, .00001f)
        assertEquals(listOf(PhotoPoint(.5f, .5f), PhotoPoint(.75f, .75f)), mark.points)
        val full = PhotoTrace(frame, 1, mutableListOf())
        full.sample(50f, 60f)
        full.sample(64f, 61f)
        assertTrue(full.overflow)
        assertNull(full.finish(PhotoInk.GOLD, 3f))
    }

    @Test fun undoResetAndDrawingLimitsAreIndependentOfZoom() {
        val dot = PhotoStroke(PhotoInk.BLACK, .01f, listOf(PhotoPoint(.25f, .25f)))
        val first = PhotoMarkup(marking = true).append(dot)
        assertEquals(first, first.append(dot.copy(pen = PhotoInk.BLUE)).undo())
        assertTrue(first.clear().marks.isEmpty())
        assertEquals(first, first.append(dot.copy(width = Float.NaN)))
        assertEquals(first, first.append(dot.copy(points = listOf(PhotoPoint(.2f, -1f)))))
        val packed = PhotoMarkup(marks = List(MAX_MARKS) { dot })
        assertEquals(0, packed.remaining)
        assertSame(packed, packed.append(dot))
        val many = PhotoMarkup().append(dot.copy(points = List(MAX_MARK_POINTS) { dot.points.single() }))
        assertSame(many, many.append(dot))
        assertEquals(MAX_MARK_POINTS, many.undo().remaining)
    }

    @Test fun reencodingReclaimsOnlyItsOwnBytesAndNeverOverrunsThePhotoBudget() {
        val item = Attachment("a", "x.png", true, 100)
        val other = item.copy(id = "b", size = MAX_PHOTOS_BYTES - 123)
        val document = other.copy(id = "c", image = false)
        val all = listOf(item, other, document)
        assertEquals(123, photoBudget(item, all, 200))
        assertEquals(100, photoBudget(item, all, 0))
        assertEquals(105, photoBudget(item, all, 5))
        assertEquals(0, photoBudget(item, listOf(other), 200))
        assertEquals(0, photoBudget(document, all, 200))
        assertEquals("x-пометки.jpg", markedName(item.name))
        assertEquals("x-пометки.jpg", markedName(markedName(item.name)))
        assertTrue(markedName("я".repeat(100)).isAttachmentName())
    }
}
