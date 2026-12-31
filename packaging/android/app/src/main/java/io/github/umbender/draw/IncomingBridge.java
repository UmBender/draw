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
        long id = LAST_ID.incrementAndGet();
        try {
            worker.execute(() -> receive(id, intent, view));
        } catch (RejectedExecutionException e) {
            // The activity ended, and nobody waits for the file.
        }
    }

    /** Takes no more work; what is left still runs. */
    void close() {
        worker.shutdown();
    }

    /** Worker thread. */
    private void receive(long id, Intent intent, boolean view) {
        File folder = new File(activity.getCacheDir(), "incoming");
        File copy = new File(folder, Long.toString(id));
        int outcome = FAILED;
        String text = "";
        try {
            if (id == 1) {
                removeLeftovers(folder);
            }
            Uri uri = view ? intent.getData() : intent.getParcelableExtra(Intent.EXTRA_STREAM);
            if (uri == null || !isForeign(uri)) {
                outcome = REFUSED;
            } else {
                String type = activity.getContentResolver().getType(uri);
                if (type == null) {
                    type = intent.getType();
                }
                text = oneLine(type) + "\n" + oneLine(FileBridge.displayName(activity, uri));
                if (!folder.isDirectory() && !folder.mkdirs()) {
                    throw new IOException("the cache folder cannot be made");
                }
                outcome = copy(uri, copy) ? DONE : TOO_LARGE;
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
                text = e.getMessage() != null ? e.getMessage() : e.getClass().getSimpleName();
            }
        }
        if (outcome != DONE) {
            copy.delete();
        }
        DrawActivity.nativeIncoming(id, outcome, text);
    }

    /**
     * Whether {@code uri} is a content address of another app. One of draw
     * itself would let another app read the private files of draw through it.
     */
    private boolean isForeign(Uri uri) {
        String authority = uri.getAuthority();
        if (!"content".equals(uri.getScheme()) || authority == null) {
            return false;
        }
        // "0@name" is the provider "name" of the user 0.
        String provider = authority.substring(authority.lastIndexOf('@') + 1);
        String own = activity.getPackageName();
        return !provider.equals(own) && !provider.startsWith(own + ".");
    }

    /** Returns false, with a part of the file written, when it is too large. */
    private boolean copy(Uri uri, File target) throws IOException {
        try (InputStream in = activity.getContentResolver().openInputStream(uri);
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

    /** Removes the copies of a process that ended before it used them. */
    private static void removeLeftovers(File folder) {
        File[] files = folder.listFiles();
        if (files != null) {
            for (File file : files) {
                file.delete();
            }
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
