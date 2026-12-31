package io.github.umbender.draw;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.system.ErrnoException;
import android.system.OsConstants;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.atomic.AtomicLong;

/**
 * Copies the file another app opens or shares with draw to cache/incoming, under
 * a number (ADR-T264-1). Each one ends in one nativeIncoming. Nothing the other
 * app says is trusted: Rust looks at the content.
 */
final class IncomingBridge {
    // Outcomes, as IncomingFailure::from_code reads them.
    private static final int DONE = 0;
    private static final int REFUSED = 1;
    private static final int TOO_LARGE = 2;
    private static final int NO_SPACE = 3;
    private static final int FAILED = 4;

    /** MAX_INCOMING_BYTES in Rust. */
    private static final long MAX_BYTES = 256L << 20;

    /** Of the process, so that an id still rises when the activity is made again. */
    private static final AtomicLong LAST_ID = new AtomicLong();

    /** Whether this process has removed the leftovers; guarded by the class. */
    private static boolean prepared;

    private final Activity activity;
    private final ExecutorService worker = Executors.newSingleThreadExecutor();

    IncomingBridge(Activity activity) {
        this.activity = activity;
    }

    /** Takes the file of {@code intent}, if it brings one. UI thread. */
    void take(Intent intent) {
        // A start from the recent apps repeats an intent that was served.
        if (intent == null
                || (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) {
            return;
        }
        boolean view = Intent.ACTION_VIEW.equals(intent.getAction());
        if (!view && !Intent.ACTION_SEND.equals(intent.getAction())) {
            return;
        }
        long id = nextId();
        try {
            worker.execute(() -> read(id, intent, view));
        } catch (RejectedExecutionException e) {
            // The activity ended, and nobody waits for the file.
        }
    }

    /** Takes no more work; what is left still runs. */
    void close() {
        worker.shutdown();
    }

    /** The next number of the folder, for {@link SessionBridge} too. */
    static long nextId() {
        return LAST_ID.incrementAndGet();
    }

    /** Worker thread. */
    private void read(long id, Intent intent, boolean view) {
        Copy copy;
        try {
            Uri uri = view ? intent.getData() : intent.getParcelableExtra(Intent.EXTRA_STREAM);
            copy = receive(activity, id, uri, intent.getType());
        } catch (ClassCastException e) {
            copy = new Copy(REFUSED, "");
        } catch (RuntimeException e) {
            copy = new Copy(FAILED, reason(e));
        }
        DrawActivity.nativeIncoming(id, copy.outcome, copy.text);
    }

    /** How the copy of one file ended, as nativeIncoming gives it to Rust. */
    static final class Copy {
        final int outcome;
        final String text;

        private Copy(int outcome, String text) {
            this.outcome = outcome;
            this.text = text;
        }
    }

    /**
     * Copies {@code uri} to cache/incoming/{@code id}. The type {@code intentType}
     * counts when the other app gives none for the address. Worker thread.
     */
    static Copy receive(Activity context, long id, Uri uri, String intentType) {
        File folder = new File(context.getCacheDir(), "incoming");
        File copy = new File(folder, Long.toString(id));
        int outcome = FAILED;
        String text = "";
        try {
            prepare(folder);
            if (uri == null || !isForeign(context, uri)) {
                outcome = REFUSED;
            } else {
                String type = context.getContentResolver().getType(uri);
                if (type == null) {
                    type = intentType;
                }
                text = oneLine(type) + "\n" + oneLine(FileBridge.displayName(context, uri));
                outcome = copy(context, uri, copy) ? DONE : TOO_LARGE;
            }
        } catch (Exception e) {
            // A full disk can also come as a file that was not found.
            if (isFull(e)) {
                outcome = NO_SPACE;
            } else if (e instanceof FileNotFoundException
                    || e instanceof SecurityException
                    || e instanceof ClassCastException) {
                outcome = REFUSED;
            } else {
                outcome = FAILED;
                text = reason(e);
            }
        }
        if (outcome != DONE) {
            copy.delete();
        }
        return new Copy(outcome, text);
    }

    private static String reason(Exception e) {
        return e.getMessage() != null ? e.getMessage() : e.getClass().getSimpleName();
    }

    /**
     * Whether {@code uri} is a content address of another app. One of draw
     * itself would let another app read the private files of draw through it.
     */
    static boolean isForeign(Activity context, Uri uri) {
        String authority = uri.getAuthority();
        if (!"content".equals(uri.getScheme()) || authority == null) {
            return false;
        }
        // "0@name" is the provider "name" of the user 0.
        String provider = authority.substring(authority.lastIndexOf('@') + 1);
        String own = context.getPackageName();
        return !provider.equals(own) && !provider.startsWith(own + ".");
    }

    /** Returns false, with a part of the file written, when it is too large. */
    private static boolean copy(Activity context, Uri uri, File target) throws IOException {
        try (InputStream in = context.getContentResolver().openInputStream(uri);
                OutputStream out = new FileOutputStream(target)) {
            if (in == null) {
                throw new FileNotFoundException();
            }
            byte[] buffer = new byte[1 << 16];
            long total = 0;
            int count;
            // The size the other app gives may be wrong: count the bytes.
            while ((count = in.read(buffer)) != -1) {
                total += count;
                if (total > MAX_BYTES) {
                    return false;
                }
                out.write(buffer, 0, count);
            }
            return true;
        }
    }

    /**
     * Makes the folder. The first call of the process removes the copies of one
     * that ended before it used them; no copy starts before that is done.
     */
    private static synchronized void prepare(File folder) throws IOException {
        File[] files = prepared ? null : folder.listFiles();
        prepared = true;
        if (files != null) {
            for (File file : files) {
                file.delete();
            }
        }
        if (!folder.isDirectory() && !folder.mkdirs()) {
            throw new IOException("the cache folder cannot be made");
        }
    }

    private static String oneLine(String text) {
        return text == null ? "" : text.replaceAll("[\\r\\n]+", " ");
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
}
