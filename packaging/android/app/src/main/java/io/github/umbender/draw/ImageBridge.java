package io.github.umbender.draw;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.ColorSpace;
import android.graphics.Matrix;
import android.media.ExifInterface;
import android.net.Uri;
import android.os.Build;
import android.provider.MediaStore;
import android.system.ErrnoException;
import android.system.OsConstants;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;

/**
 * Lets the person pick a photo or an image file, or take a photo, and turns it
 * into a PNG of a limited size, the right side up (ADR-T258-1). A request ends
 * in one nativeImageResult. Rust owns the folder of the request: this class
 * never makes it.
 */
final class ImageBridge {
    // Sources, as ImageSource::code gives them.
    private static final int PHOTOS = 0;
    private static final int FILE = 1;
    private static final int CAMERA = 2;
    private static final int CLIPBOARD = 3;

    // Outcomes, as ImageOutcome::from_code and ImageFailure::from_code read them.
    private static final int DONE = 0;
    private static final int CANCELLED = 1;
    private static final int FAILED = 2;
    private static final int NO_CAMERA = 3;
    private static final int DAMAGED = 4;
    private static final int NO_SPACE = 5;

    /** Request code; FileBridge has 1 and PdfBridge 2. */
    private static final int PICK_IMAGE = 3;

    private final Activity activity;
    private final ExecutorService worker = Executors.newSingleThreadExecutor();

    // The request an activity is open for; UI thread only.
    private long pickerId;
    private int pickerSource;
    private File pickerFolder;

    ImageBridge(Activity activity) {
        this.activity = activity;
    }

    /** Asks for the image of the request {@code id}; from any thread. */
    void pick(long id, int source, String folder) {
        activity.runOnUiThread(() -> {
            try {
                if (source == CLIPBOARD) {
                    paste(id, new File(folder));
                    return;
                }
                activity.startActivityForResult(request(id, source), PICK_IMAGE);
                pickerId = id;
                pickerSource = source;
                pickerFolder = new File(folder);
            } catch (ActivityNotFoundException e) {
                if (source == CAMERA) {
                    report(id, NO_CAMERA, "");
                } else {
                    fail(id, e);
                }
            } catch (Exception e) {
                fail(id, e);
            }
        });
    }

    /** Converts the image of the clipboard. UI thread. */
    private void paste(long id, File folder) throws IOException {
        ClipData clip = activity.getSystemService(ClipboardManager.class).getPrimaryClip();
        Uri uri = clip == null || clip.getItemCount() == 0 ? null : clip.getItemAt(0).getUri();
        if (uri == null) {
            throw new IOException("the clipboard has no image file");
        }
        worker.execute(() -> convert(id, uri, "", folder));
    }

    /** The other app closed: converts what it gave. UI thread. */
    void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode != PICK_IMAGE || pickerFolder == null) {
            return;
        }
        long id = pickerId;
        File folder = pickerFolder;
        pickerFolder = null;
        // The camera wrote to the address it was given.
        boolean camera = pickerSource == CAMERA;
        Uri uri = camera || data == null ? null : data.getData();
        if (resultCode != Activity.RESULT_OK || (uri == null && !camera)) {
            report(id, CANCELLED, "");
            return;
        }
        try {
            worker.execute(() -> convert(id, uri, "", folder));
        } catch (RejectedExecutionException e) {
            fail(id, e);
        }
    }

    /** Takes no more work; what is left still runs. */
    void close() {
        worker.shutdown();
    }

    private Intent request(long id, int source) {
        if (source == CAMERA) {
            Uri address = CameraProvider.address(activity, id);
            Intent capture = new Intent(MediaStore.ACTION_IMAGE_CAPTURE)
                    .putExtra(MediaStore.EXTRA_OUTPUT, address)
                    .addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
            // The grant covers the clip data, not the extras.
            capture.setClipData(ClipData.newRawUri("", address));
            return capture;
        }
        if (source == PHOTOS && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            return new Intent(MediaStore.ACTION_PICK_IMAGES).setType("image/*");
        }
        return new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("image/*");
    }

    /**
     * Makes the PNG of {@code uri}, or for null of the file "original" that is in
     * {@code folder} already, called {@code name}. Worker thread.
     */
    private void convert(long id, Uri uri, String name, File folder) {
        Bitmap decoded = null;
        Bitmap image = null;
        try {
            File original = new File(folder, "original");
            if (uri != null) {
                try (InputStream in = activity.getContentResolver().openInputStream(uri);
                        OutputStream out = new FileOutputStream(original)) {
                    if (in == null) {
                        throw new IOException("the file cannot be read");
                    }
                    FileBridge.pipe(in, out);
                }
                name = FileBridge.displayName(activity, uri);
            }
            BitmapFactory.Options bounds = readBounds(original);
            long target = bounds.outWidth > 0 && bounds.outHeight > 0
                    ? DrawActivity.nativeImageTarget(bounds.outWidth, bounds.outHeight)
                    : 0;
            if (target == 0) {
                report(id, DAMAGED, "");
                return;
            }
            int width = (int) (target >>> 32);
            int height = (int) target;
            BitmapFactory.Options options = new BitmapFactory.Options();
            // The largest power of two that leaves no side under the target.
            options.inSampleSize = 1;
            while (bounds.outWidth / (options.inSampleSize * 2) >= width
                    && bounds.outHeight / (options.inSampleSize * 2) >= height) {
                options.inSampleSize *= 2;
            }
            options.inPreferredConfig = Bitmap.Config.ARGB_8888;
            options.inPreferredColorSpace = ColorSpace.get(ColorSpace.Named.SRGB);
            decoded = BitmapFactory.decodeFile(original.getPath(), options);
            if (decoded == null) {
                report(id, DAMAGED, "");
                return;
            }
            // The target has the axes of the stored file: scale, then turn.
            Matrix matrix = orient(original);
            matrix.preScale(
                    (float) width / decoded.getWidth(), (float) height / decoded.getHeight());
            image = Bitmap.createBitmap(
                    decoded, 0, 0, decoded.getWidth(), decoded.getHeight(), matrix, true);
            try (OutputStream out = new FileOutputStream(new File(folder, "image.png"))) {
                if (!image.compress(Bitmap.CompressFormat.PNG, 100, out)) {
                    report(id, NO_SPACE, "");
                    return;
                }
            }
            report(id, DONE, name.replaceAll("[\\r\\n]+", " "));
        } catch (Exception | OutOfMemoryError e) {
            if (isFull(e)) {
                report(id, NO_SPACE, "");
            } else {
                fail(id, e);
            }
        } finally {
            // Both may be the same bitmap; a second call does nothing.
            if (image != null) {
                image.recycle();
            }
            if (decoded != null) {
                decoded.recycle();
            }
        }
    }

    /** Converts the file "original" of {@code folder}; from any thread. */
    void convertFile(long id, String folder, String name) {
        try {
            worker.execute(() -> convert(id, null, name, new File(folder)));
        } catch (RejectedExecutionException e) {
            fail(id, e);
        }
    }

    /** The size of the image in {@code file}, with no pixel decoded. */
    private static BitmapFactory.Options readBounds(File file) {
        BitmapFactory.Options bounds = new BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(file.getPath(), bounds);
        return bounds;
    }

    /** The turn that puts the pixels of {@code file} the right side up. */
    private static Matrix orient(File file) {
        Matrix matrix = new Matrix();
        int orientation;
        try {
            orientation = new ExifInterface(file.getPath()).getAttributeInt(
                    ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL);
        } catch (IOException e) {
            return matrix;
        }
        switch (orientation) {
            case ExifInterface.ORIENTATION_FLIP_HORIZONTAL:
                matrix.postScale(-1, 1);
                break;
            case ExifInterface.ORIENTATION_ROTATE_180:
                matrix.postRotate(180);
                break;
            case ExifInterface.ORIENTATION_FLIP_VERTICAL:
                matrix.postScale(1, -1);
                break;
            case ExifInterface.ORIENTATION_TRANSPOSE:
                matrix.postRotate(90);
                matrix.postScale(-1, 1);
                break;
            case ExifInterface.ORIENTATION_ROTATE_90:
                matrix.postRotate(90);
                break;
            case ExifInterface.ORIENTATION_TRANSVERSE:
                matrix.postRotate(270);
                matrix.postScale(-1, 1);
                break;
            case ExifInterface.ORIENTATION_ROTATE_270:
                matrix.postRotate(270);
                break;
            default:
                // Upright already, or a value nobody defined.
                break;
        }
        return matrix;
    }

    private static boolean isFull(Throwable e) {
        for (Throwable cause = e; cause != null; cause = cause.getCause()) {
            if (cause instanceof ErrnoException
                    && ((ErrnoException) cause).errno == OsConstants.ENOSPC) {
                return true;
            }
        }
        return false;
    }

    private static void fail(long id, Throwable e) {
        String reason = e.getMessage();
        report(id, FAILED, reason != null ? reason : e.getClass().getSimpleName());
    }

    private static void report(long id, int outcome, String text) {
        DrawActivity.nativeImageResult(id, outcome, text);
    }
}
