package io.github.umbender.draw;

import android.annotation.TargetApi;
import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;

/**
 * Takes a file that Rust wrote to the app cache to the gallery, to a folder the
 * person picks or to the share screen (ADR-T242-1). Every request ends in one
 * nativeFileResult; an exception becomes a failed one. Rust allows one request
 * at a time.
 */
final class FileBridge {
    // Outcomes, as FileOutcome::from_code reads them.
    private static final int DONE = 0;
    private static final int CANCELLED = 1;
    private static final int FAILED = 2;

    // Targets, as in the Rust enum FileTarget.
    private static final int GALLERY = 0;
    private static final int FOLDER = 1;
    private static final int SHARE = 2;
    private static final int CLIPBOARD = 3;

    private static final int PICK_DOCUMENT = 1;
    private static final String GALLERY_PLACE = Environment.DIRECTORY_PICTURES + "/draw";
    private static final long SHARE_LIFE_MS = 24L * 60 * 60 * 1000;

    private final Activity activity;
    private final ExecutorService worker = Executors.newSingleThreadExecutor();

    // The request the picker is open for; UI thread only.
    private long pickerId;
    private File pickerSource;

    /** A step of a request; gives the name of the place the file went to. */
    private interface Step {
        String run() throws Exception;
    }

    FileBridge(Activity activity) {
        this.activity = activity;
    }

    /** Starts the request {@code id}; from any thread. */
    void send(long id, int target, String path, String name, String mime) {
        activity.runOnUiThread(() -> {
            try {
                start(id, target, new File(path), name, mime);
            } catch (Exception e) {
                fail(id, e);
            }
        });
    }

    private void start(long id, int target, File source, String name, String mime)
            throws IOException {
        switch (target) {
            case GALLERY:
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    worker.execute(() -> finish(id, () -> saveToGallery(source, name, mime)));
                } else {
                    // The gallery would need a storage permission here.
                    pickDocument(id, source, name, mime);
                }
                break;
            case FOLDER:
                pickDocument(id, source, name, mime);
                break;
            case SHARE:
                worker.execute(() ->
                        share(id, source, name, uri -> openShareScreen(uri, name, mime)));
                break;
            case CLIPBOARD:
                worker.execute(() -> share(id, source, name, this::copyAddress));
                break;
            default:
                throw new IOException("unknown target " + target);
        }
    }

    /** The picker closed: copies the file to the chosen document. UI thread. */
    void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode != PICK_DOCUMENT || pickerSource == null) {
            return;
        }
        long id = pickerId;
        File source = pickerSource;
        pickerSource = null;
        Uri uri = data == null ? null : data.getData();
        if (resultCode != Activity.RESULT_OK || uri == null) {
            report(id, CANCELLED, "");
            return;
        }
        try {
            worker.execute(() -> finish(id, () -> {
                copy(source, uri);
                return displayName(activity, uri);
            }));
        } catch (Exception e) {
            fail(id, e);
        }
    }

    /** Takes no more work; a copy that runs still ends. */
    void close() {
        worker.shutdown();
    }

    private void pickDocument(long id, File source, String name, String mime) {
        Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType(mime)
                .putExtra(Intent.EXTRA_TITLE, name);
        activity.startActivityForResult(intent, PICK_DOCUMENT);
        pickerId = id;
        pickerSource = source;
    }

    /** Adds the image to the gallery, hidden from other apps until it is complete. */
    @TargetApi(Build.VERSION_CODES.Q)
    private String saveToGallery(File source, String name, String mime) throws IOException {
        ContentResolver resolver = activity.getContentResolver();
        ContentValues row = new ContentValues();
        row.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
        row.put(MediaStore.MediaColumns.MIME_TYPE, mime);
        row.put(MediaStore.MediaColumns.RELATIVE_PATH, GALLERY_PLACE);
        row.put(MediaStore.MediaColumns.IS_PENDING, 1);
        Uri images = MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);
        Uri uri = resolver.insert(images, row);
        if (uri == null) {
            throw new IOException("the gallery refused the image");
        }
        try {
            copy(source, uri);
            ContentValues complete = new ContentValues();
            complete.put(MediaStore.MediaColumns.IS_PENDING, 0);
            if (resolver.update(uri, complete, null, null) == 0) {
                throw new IOException("the gallery lost the image");
            }
        } catch (IOException | RuntimeException e) {
            try {
                resolver.delete(uri, null, null);
            } catch (RuntimeException suppressed) {
                e.addSuppressed(suppressed);
            }
            throw e;
        }
        return GALLERY_PLACE;
    }

    /**
     * Copies the file for the other app, then hands its address to {@code next}
     * on the UI thread. Worker thread.
     */
    private void share(long id, File source, String name, Consumer<Uri> next) {
        try {
            File folder = ShareProvider.folder(activity);
            deleteOldShares(folder);
            String entry = System.currentTimeMillis() + "-" + id;
            File target = new File(new File(folder, entry), name);
            if (!target.getParentFile().mkdirs()) {
                throw new IOException("no room for the file to share");
            }
            try (InputStream in = new FileInputStream(source);
                    OutputStream out = new FileOutputStream(target)) {
                pipe(in, out);
            }
            Uri uri = ShareProvider.address(activity, entry, name);
            activity.runOnUiThread(() -> finish(id, () -> {
                next.accept(uri);
                return "";
            }));
        } catch (Exception e) {
            fail(id, e);
        }
    }

    private void openShareScreen(Uri uri, String name, String mime) {
        Intent intent = new Intent(Intent.ACTION_SEND)
                .setType(mime)
                .putExtra(Intent.EXTRA_STREAM, uri)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        // The grant covers the addresses in the clip data.
        intent.setClipData(ClipData.newRawUri(name, uri));
        activity.startActivity(Intent.createChooser(intent, null));
    }

    /** Android lets the app that pastes read the address of a clip. */
    private void copyAddress(Uri uri) {
        ClipData clip = ClipData.newUri(activity.getContentResolver(), "draw image", uri);
        activity.getSystemService(ClipboardManager.class).setPrimaryClip(clip);
    }

    /** The receiving app may read late, so a copy stays for a day. */
    private static void deleteOldShares(File folder) {
        File[] entries = folder.listFiles();
        if (entries == null) {
            return;
        }
        long oldest = System.currentTimeMillis() - SHARE_LIFE_MS;
        for (File entry : entries) {
            if (entry.lastModified() >= oldest) {
                continue;
            }
            File[] files = entry.listFiles();
            if (files != null) {
                for (File file : files) {
                    file.delete();
                }
            }
            entry.delete();
        }
    }

    private void copy(File source, Uri target) throws IOException {
        // "t" shortens a longer file the person chose to replace.
        try (InputStream in = new FileInputStream(source);
                OutputStream out = activity.getContentResolver().openOutputStream(target, "wt")) {
            if (out == null) {
                throw new IOException("the file cannot be written");
            }
            pipe(in, out);
        }
    }

    static void pipe(InputStream in, OutputStream out) throws IOException {
        byte[] buffer = new byte[64 * 1024];
        int read;
        while ((read = in.read(buffer)) != -1) {
            out.write(buffer, 0, read);
        }
    }

    /** The name of a document; empty when its provider does not say. */
    static String displayName(Activity activity, Uri uri) {
        String[] columns = {OpenableColumns.DISPLAY_NAME};
        try (Cursor cursor =
                activity.getContentResolver().query(uri, columns, null, null, null)) {
            if (cursor != null && cursor.moveToFirst() && !cursor.isNull(0)) {
                return cursor.getString(0);
            }
        } catch (RuntimeException e) {
            // The file is there; only its name is unknown.
        }
        return "";
    }

    /** Runs the last step of the request {@code id} and reports how it ended. */
    private static void finish(long id, Step step) {
        String place;
        try {
            place = step.run();
        } catch (Exception e) {
            fail(id, e);
            return;
        }
        report(id, DONE, place);
    }

    private static void fail(long id, Exception e) {
        String reason = e.getMessage();
        report(id, FAILED, reason != null ? reason : e.getClass().getSimpleName());
    }

    private static void report(long id, int outcome, String text) {
        DrawActivity.nativeFileResult(id, outcome, text);
    }
}
