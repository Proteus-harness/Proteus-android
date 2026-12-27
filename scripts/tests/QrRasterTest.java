package dev.proteus.gpuilab;

import java.io.IOException;

public final class QrRasterTest {
    private static int pixel(int x, int y) {
        return (x * 197461 + y * 1489) ^ 0xf0c57718;
    }

    private static void check(int width, int height) throws IOException {
        int[][] used = new int[1][];
        byte[] gray = QrRaster.luminance(width, height, (buffer, offset, stride, x, y, w, h) -> {
            if (buffer.length > 65536 || (used[0] != null && used[0] != buffer))
                throw new AssertionError("scratch must be bounded and reused");
            used[0] = buffer;
            for (int j = 0; j < h; j++)
                for (int i = 0; i < w; i++)
                    buffer[offset + j * stride + i] = pixel(x+i, y+j);
        });
        if (gray.length != width * height) throw new AssertionError("wrong image size");
        for (int y = 0; y < height; y++)
            for (int x = 0; x < width; x++) {
                int p = pixel(x, y);
                int expected = ((p >>> 16 & 255) + 2 * (p >>> 8 & 255) + (p & 255)) / 4;
                if ((gray[y*width+x] & 255) != expected) throw new AssertionError(x + "," + y);
            }
    }

    public static void main(String[] args) throws Exception {
        check(1, 1);
        check(1, 77777);
        check(65539, 3);
        check(1536, 1536);
        check(2000, 2000);
        for (int[] bad : new int[][] {{0,1}, {1,0}, {-1,-1}, {2001,2000}, {Integer.MAX_VALUE,3}}) {
            try {
                QrRaster.luminance(bad[0], bad[1], (a,b,c,d,e,f,g) -> { throw new AssertionError(); });
                throw new AssertionError("expected rejection");
            } catch (IOException expected) {}
        }
    }
}
