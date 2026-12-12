package dev.proteus.remote

import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.ByteBuffer

class QrReaderTest {
    @Test fun decodesRotatedQrWithPaddedRowsWithoutReadingPastTheLastPixel() {
        val input = invitation()
        val width = 512
        val stride = width + 16
        val qr = QRCodeWriter().encode(input, BarcodeFormat.QR_CODE, width, width)
        val frame = ByteBuffer.allocateDirect(stride * (width - 1) + width)
        for (y in 0 until width) for (x in 0 until width) {
            frame.put(y * stride + x, if (qr[y, width - 1 - x]) 0.toByte() else (-1).toByte())
        }
        val reader = QrReader()
        assertTrue(reader.decode(frame, width, width, stride) == input)
        assertNull(reader.decode(frame, width, width, stride + 1))
    }
}
