package dev.proteus.remote

import com.google.zxing.BinaryBitmap
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.nio.ByteBuffer

/** CameraX YUV_420_888 plane 0 is luma, with one byte per pixel and optional row padding. */
internal class QrReader {
    private val reader = QRCodeReader()
    private var pixels = ByteArray(0)

    fun decode(source: ByteBuffer, width: Int, height: Int, stride: Int): String? {
        if (width !in 1..stride || height < 1 || (height - 1L) * stride + width > source.remaining()) return null
        val input = source.slice()
        if (pixels.size != width * height) pixels = ByteArray(width * height)
        for (row in 0 until height) {
            input.position(row * stride)
            input.get(pixels, row * width, width)
        }
        val luma = PlanarYUVLuminanceSource(pixels, width, height, 0, 0, width, height, false)
        return try {
            reader.decode(BinaryBitmap(HybridBinarizer(luma))).text
        } catch (_: ReaderException) {
            null
        } finally {
            reader.reset()
        }
    }
}
