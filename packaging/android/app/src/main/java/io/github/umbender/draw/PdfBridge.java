package io.github.umbender.draw;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.pdf.PdfRenderer;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;

/**
 * Lets the person pick a PDF and draws its pages to PNG files (ADR-T253-1).
 * An opening and a page each end in one nativePdfResult; an exception becomes a
 * failed one. Rust asks for one page at a time, and owns the folder of the
 * document: this class never makes it, so nothing is written after a close.
 */
final class PdfBridge {
    // Outcomes, as PdfOpen::from_code and PdfFailure::from_code read them.
    private static final int DONE = 0;
    private static final int CANCELLED = 1;
    private static final int FAILED = 2;
    private static final int PASSWORD = 3;
    private static final int DAMAGED = 4;

    /** Request code of the picker; FileBridge has 1. */
    private static final int OPEN_PDF = 2;

    private final Activity activity;
    private final ExecutorService worker = Executors.newSingleThreadExecutor();

    /** Deflates the strips of a page while the worker waits. */
    private final ExecutorService packers = Executors.newFixedThreadPool(PngWriter.STRIPS);

    // The opening the picker is open for; UI thread only.
    private long pickerDoc;
    private File pickerFolder;

    // The open document; worker thread only.
    private long openDoc;
    private PdfRenderer renderer;

    PdfBridge(Activity activity) {
        this.activity = activity;
    }

    /** Opens the picker for the document {@code doc}; from any thread. */
    void open(long doc, String folder) {
        activity.runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE)
                        .setType("application/pdf");
                activity.startActivityForResult(intent, OPEN_PDF);
                pickerDoc = doc;
                pickerFolder = new File(folder);
            } catch (Exception e) {
                fail(doc, e);
            }
        });
    }

    /** Opens document.pdf of {@code folder}, called {@code name}; from any thread. */
    void openFile(long doc, String folder, String name) {
        // Through the UI thread, as closePdf, so that the two keep their order.
        activity.runOnUiThread(() -> {
            try {
                worker.execute(() -> openCopy(doc, name, new File(folder, "document.pdf")));
            } catch (RejectedExecutionException e) {
                fail(doc, e);
            }
        });
    }

    /** The picker closed: copies and opens the chosen document. UI thread. */
    void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode != OPEN_PDF || pickerFolder == null) {
            return;
        }
        long doc = pickerDoc;
        File folder = pickerFolder;
        pickerFolder = null;
        Uri uri = data == null ? null : data.getData();
        if (resultCode != Activity.RESULT_OK || uri == null) {
            report(doc, CANCELLED, "");
            return;
        }
        try {
            worker.execute(() -> openDocument(doc, uri, new File(folder, "document.pdf")));
        } catch (RejectedExecutionException e) {
            fail(doc, e);
        }
    }

    /** Draws a page, counted from 0, to the PNG file {@code path}; from any thread. */
    void renderPage(long doc, int page, int width, int height, String path) {
        worker.execute(() -> drawPage(doc, page, width, height, new File(path)));
    }

    /** Forgets the document {@code doc}, open or opening; from any thread. */
    void closePdf(long doc) {
        // Through the UI thread, as an opening, so that the two keep their order.
        activity.runOnUiThread(() -> {
            if (pickerDoc == doc) {
                pickerFolder = null;
            }
            try {
                worker.execute(() -> {
                    if (openDoc == doc) {
                        closeRenderer();
                    }
                });
            } catch (RejectedExecutionException e) {
                // The activity ended, and close() freed the renderer.
            }
        });
    }

    /** Frees the renderer after the work that is left, and takes no more. */
    void close() {
        worker.execute(() -> {
            closeRenderer();
            // The worker used them last.
            packers.shutdown();
        });
        worker.shutdown();
    }

    /** Worker thread. */
    private void openDocument(long doc, Uri uri, File copy) {
        try {
            closeRenderer();
            try (InputStream in = activity.getContentResolver().openInputStream(uri);
                    OutputStream out = new FileOutputStream(copy)) {
                if (in == null) {
                    throw new IOException("the file cannot be read");
                }
                FileBridge.pipe(in, out);
            }
            openCopy(doc, FileBridge.displayName(activity, uri), copy);
        } catch (Exception | OutOfMemoryError e) {
            closeRenderer();
            fail(doc, e);
        }
    }

    /** Opens {@code copy}, called {@code title}. Worker thread. */
    private void openCopy(long doc, String title, File copy) {
        try {
            closeRenderer();
            String name = title.replaceAll("[\\r\\n]+", " ");
            ParcelFileDescriptor file =
                    ParcelFileDescriptor.open(copy, ParcelFileDescriptor.MODE_READ_ONLY);
            // Only here a SecurityException means a password: the provider of
            // the document can throw one too.
            try {
                renderer = new PdfRenderer(file);
                openDoc = doc;
            } catch (SecurityException e) {
                report(doc, PASSWORD, "");
            } catch (IOException e) {
                report(doc, DAMAGED, "");
            } finally {
                if (renderer == null) {
                    file.close();
                }
            }
            if (renderer != null) {
                report(doc, DONE, name + pageSizes());
            }
        } catch (Exception | OutOfMemoryError e) {
            closeRenderer();
            fail(doc, e);
        }
    }

    /** A line with the width and height in points for each page. Worker thread. */
    private String pageSizes() {
        StringBuilder sizes = new StringBuilder();
        for (int i = 0; i < renderer.getPageCount(); i++) {
            int width = 0;
            int height = 0;
            try (PdfRenderer.Page page = renderer.openPage(i)) {
                width = page.getWidth();
                height = page.getHeight();
            } catch (RuntimeException e) {
                // A page of size 0 fails alone, in Rust.
            }
            sizes.append('\n').append(width).append(' ').append(height);
        }
        return sizes.toString();
    }

    /** Worker thread. */
    private void drawPage(long doc, int index, int width, int height, File target) {
        Bitmap image = null;
        try {
            if (renderer == null || openDoc != doc) {
                throw new IOException("the PDF is closed");
            }
            image = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
            // A page has no paper of its own: it would come out transparent.
            image.eraseColor(Color.WHITE);
            try (PdfRenderer.Page page = renderer.openPage(index)) {
                page.render(image, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
            }
            try (OutputStream out = new FileOutputStream(target)) {
                PngWriter.write(image, out, packers);
            }
            report(doc, DONE, "");
        } catch (Exception | OutOfMemoryError e) {
            fail(doc, e);
        } finally {
            if (image != null) {
                image.recycle();
            }
        }
    }

    /** Worker thread. */
    private void closeRenderer() {
        if (renderer != null) {
            renderer.close();
            renderer = null;
        }
        openDoc = 0;
    }

    private static void fail(long doc, Throwable e) {
        String reason = e.getMessage();
        report(doc, FAILED, reason != null ? reason : e.getClass().getSimpleName());
    }

    private static void report(long doc, int outcome, String text) {
        DrawActivity.nativePdfResult(doc, outcome, text);
    }
}
