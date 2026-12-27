package dev.proteus.gpuilab;

import java.io.IOException;

/** Convert software bitmap pixels to ZXing luminance without retaining a second full ARGB image. */
final class QrRaster {
    private QrRaster() {}
    interface Pixels {
        // Same signature/stride contract as Bitmap.getPixels.
        void read(int[] target, int offset, int stride, int x, int y, int width, int height);
    }

    static byte[] luminance(int width, int height, Pixels pixels) throws IOException {
        long area = (long) width * height;
        if (width <= 0 || height <= 0 || area > 4_000_000) throw new IOException("QR image size");
        byte[] gray = new byte[(int) area];
        // Batch JNI calls across complete rows when possible. An unusually wide
        // single line is tiled horizontally too. Don't allocate a second full
        // set of pixels for small camera thumbnails.
        int budget = Math.max(1, Math.min(64 * 1024, gray.length / 2));
        int tileWidth = Math.min(budget, width);
        int tileHeight = Math.min(height, budget / tileWidth);
        int[] tile = new int[tileWidth * tileHeight];
        for (int y = 0; y < height; y += tileHeight) {
            int rows = Math.min(tileHeight, height - y);
            for (int x = 0; x < width; x += tileWidth) {
                int columns = Math.min(tileWidth, width - x);
                pixels.read(tile, 0, columns, x, y, columns, rows);
                // If the tile spans several rows it always covers the full width.
                int dst = y * width + x;
                for (int i = 0; i < columns * rows; i++) {
                    int p = tile[i];
                    int green = (p >>> 8) & 255;
                    gray[dst + i] = (byte) (((p >>> 16 & 255) + 2 * green + (p & 255)) >>> 2);
                }
            }
        }
        return gray;
    }
}
