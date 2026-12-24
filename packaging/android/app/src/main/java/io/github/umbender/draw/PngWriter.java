package io.github.umbender.draw;

import android.graphics.Bitmap;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InterruptedIOException;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Future;
import java.util.zip.Adler32;
import java.util.zip.CRC32;
import java.util.zip.Deflater;

/**
 * Writes the opaque picture of a page as a PNG, much faster than
 * Bitmap.compress (ADR-T274-1): in grey when it has no colour, and in strips
 * that are deflated at the same time.
 */
final class PngWriter {
    /** How many strips a picture is cut into. */
    static final int STRIPS = 4;

    private static final byte[] SIGNATURE = {(byte) 0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n'};

    private PngWriter() {
    }

    /** The rows from {@code top} on, filtered for the PNG, and their deflated bytes. */
    private static final class Strip {
        byte[] rows;
        byte[] packed;
    }

    /** Writes {@code image}, whose pixels are opaque, using the threads of {@code packers}. */
    static void write(Bitmap image, OutputStream out, ExecutorService packers)
            throws IOException {
        int height = image.getHeight();
        List<Strip> strips = pack(image, true, packers);
        boolean grey = strips != null;
        if (!grey) {
            strips = pack(image, false, packers);
        }

        out.write(SIGNATURE);
        byte[] head = new byte[13];
        putInt(head, 0, image.getWidth());
        putInt(head, 4, height);
        head[8] = 8;
        head[9] = (byte) (grey ? 0 : 2);
        chunk(out, "IHDR", head);

        // One zlib stream: its header, the strips, the sum of all the rows.
        Adler32 sum = new Adler32();
        ByteArrayOutputStream data = new ByteArrayOutputStream(1 << 20);
        data.write(0x78);
        data.write(0x01);
        for (Strip strip : strips) {
            sum.update(strip.rows, 0, strip.rows.length);
            data.write(strip.packed, 0, strip.packed.length);
        }
        byte[] tail = new byte[4];
        putInt(tail, 0, (int) sum.getValue());
        data.write(tail, 0, tail.length);
        chunk(out, "IDAT", data.toByteArray());
        chunk(out, "IEND", new byte[0]);
    }

    /** The strips of {@code image}; null when grey was asked for and it has colour. */
    private static List<Strip> pack(Bitmap image, boolean grey, ExecutorService packers)
            throws IOException {
        int height = image.getHeight();
        List<Future<Strip>> running = new ArrayList<>();
        for (int i = 0; i < STRIPS; i++) {
            int top = (int) ((long) height * i / STRIPS);
            int end = (int) ((long) height * (i + 1) / STRIPS);
            boolean last = i == STRIPS - 1;
            running.add(packers.submit(() -> strip(image, top, end, grey, last)));
        }
        // All of them end before the caller frees the picture.
        List<Strip> strips = new ArrayList<>();
        Throwable failure = null;
        boolean colour = false;
        for (Future<Strip> one : running) {
            try {
                Strip strip = one.get();
                colour |= strip == null;
                strips.add(strip);
            } catch (ExecutionException e) {
                failure = e.getCause();
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                throw new InterruptedIOException("the page was given up");
            }
        }
        if (failure != null) {
            throw new IOException("the page cannot be packed", failure);
        }
        return colour ? null : strips;
    }

    /** The rows from {@code top} to {@code end}; null when they should be grey and are not. */
    private static Strip strip(Bitmap image, int top, int end, boolean grey, boolean last) {
        int width = image.getWidth();
        int[] row = new int[width];
        byte[] rows = new byte[(width * (grey ? 1 : 3) + 1) * (end - top)];
        int at = 0;
        for (int y = top; y < end; y++) {
            image.getPixels(row, 0, width, 0, y, width, 1);
            if (grey) {
                rows[at++] = 0;
                for (int pixel : row) {
                    if (((pixel ^ (pixel >> 8)) & 0xffff) != 0) {
                        return null;
                    }
                    rows[at++] = (byte) pixel;
                }
            } else {
                // Filter 1: each pixel less the one before it.
                rows[at++] = 1;
                int before = 0;
                for (int pixel : row) {
                    rows[at++] = (byte) ((pixel >> 16) - (before >> 16));
                    rows[at++] = (byte) ((pixel >> 8) - (before >> 8));
                    rows[at++] = (byte) (pixel - before);
                    before = pixel;
                }
            }
        }

        Deflater deflater = new Deflater(Deflater.BEST_SPEED, true);
        try {
            deflater.setInput(rows);
            if (last) {
                deflater.finish();
            }
            ByteArrayOutputStream packed = new ByteArrayOutputStream(1 << 18);
            byte[] part = new byte[1 << 16];
            int count;
            // A strip that is not the last one ends on a whole byte.
            int flush = last ? Deflater.NO_FLUSH : Deflater.SYNC_FLUSH;
            do {
                count = deflater.deflate(part, 0, part.length, flush);
                packed.write(part, 0, count);
            } while (last ? !deflater.finished() : count == part.length);
            Strip strip = new Strip();
            strip.rows = rows;
            strip.packed = packed.toByteArray();
            return strip;
        } finally {
            deflater.end();
        }
    }

    private static void chunk(OutputStream out, String kind, byte[] data) throws IOException {
        byte[] name = new byte[4];
        for (int i = 0; i < 4; i++) {
            name[i] = (byte) kind.charAt(i);
        }
        CRC32 crc = new CRC32();
        crc.update(name);
        crc.update(data);
        byte[] number = new byte[4];
        putInt(number, 0, data.length);
        out.write(number);
        out.write(name);
        out.write(data);
        putInt(number, 0, (int) crc.getValue());
        out.write(number);
    }

    private static void putInt(byte[] into, int at, int value) {
        into[at] = (byte) (value >> 24);
        into[at + 1] = (byte) (value >> 16);
        into[at + 2] = (byte) (value >> 8);
        into[at + 3] = (byte) value;
    }
}
