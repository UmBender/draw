package io.github.umbender.draw;

import android.app.Activity;
import android.content.ClipData;
import android.content.Intent;
import android.net.Uri;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;

/**
 * Takes the messages of a study session and writes files to the addresses they
 * lend (ADR-T232-1). Each message ends in one nativeSession, and each write in
 * one nativeSessionWritten. Rust judges the fields of a message.
 */
final class SessionBridge {
    private static final String ACTION = "io.github.umbender.draw.action.SESSION";

    /** SESSION_VERSION in Rust. */
    private static final int VERSION = 1;

    /** The outcome of a message that lends no PDF. */
    private static final int NO_PDF = -1;

    // What each place of the ClipData is.
    private static final int DOCUMENT = 0;
    private static final int PICTURE = 1;
    private static final int PDF = 2;

    private final Activity activity;
    private final ExecutorService reader = Executors.newSingleThreadExecutor();
    /** Apart from the reader, so that a large PDF does not hold back a write. */
    private final ExecutorService writer = Executors.newSingleThreadExecutor();

    SessionBridge(Activity activity) {
        this.activity = activity;
    }

    /** Takes the message of {@code intent}, if it is one. UI thread. */
    void take(Intent intent) {
        // A start from the recent apps repeats an intent that was served.
        if (intent == null
                || (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0
                || !ACTION.equals(intent.getAction())) {
            return;
        }
        long id = IncomingBridge.nextId();
        try {
            reader.execute(() -> read(id, intent));
        } catch (RejectedExecutionException e) {
            // The activity ended, and nobody waits for the message.
        }
    }

    /** Copies the file {@code from} to the address {@code to}. */
    void write(long id, String from, String to) {
        try {
            writer.execute(() -> DrawActivity.nativeSessionWritten(id, send(from, to)));
        } catch (RejectedExecutionException e) {
            DrawActivity.nativeSessionWritten(id, "draw is closing");
        }
    }

    /** Takes no more work; what is left still runs. */
    void close() {
        reader.shutdown();
        writer.shutdown();
    }

    /** Worker thread: the extras of another app can fail to unpack. */
    private void read(long id, Intent intent) {
        int version = VERSION;
        int outcome = NO_PDF;
        String text = "";
        // Rust refuses a message without its fields.
        String fields = "";
        try {
            version = intent.getIntExtra("version", 0);
            // Another version may mean something else by the rest.
            if (version == VERSION) {
                String kind = field(intent.getStringExtra("kind"));
                ClipData clip = intent.getClipData();
                Uri pdf = "question".equals(kind) ? address(clip, PDF) : null;
                String all = String.join("\n",
                        kind,
                        field(intent.getStringExtra("session")),
                        field(intent.getStringExtra("question")),
                        Integer.toString(intent.getIntExtra("page", 0)),
                        foreign(address(clip, DOCUMENT)),
                        foreign(address(clip, PICTURE)));
                if (pdf != null) {
                    IncomingBridge.Copy copy = IncomingBridge.receive(activity, id, pdf, null);
                    outcome = copy.outcome;
                    text = copy.text;
                }
                fields = all;
            }
        } catch (RuntimeException e) {
            // The fields stay empty.
        }
        DrawActivity.nativeSession(id, version, outcome, text, fields);
    }

    /** Worker thread. Returns why it failed, or an empty text. */
    private String send(String from, String to) {
        try {
            Uri uri = Uri.parse(to);
            if (!IncomingBridge.isForeign(activity, uri)) {
                return "the address is not of another app";
            }
            try (InputStream in = new FileInputStream(new File(from));
                    OutputStream out = activity.getContentResolver().openOutputStream(uri, "wt")) {
                if (out == null) {
                    throw new FileNotFoundException("the other app gave no file");
                }
                byte[] buffer = new byte[1 << 16];
                int count;
                while ((count = in.read(buffer)) != -1) {
                    out.write(buffer, 0, count);
                }
            }
            return "";
        } catch (SecurityException e) {
            return "the other app does not lend the address any more";
        } catch (IOException | RuntimeException e) {
            String reason = e.getMessage();
            return reason == null || reason.isEmpty() ? e.getClass().getSimpleName() : reason;
        }
    }

    private static Uri address(ClipData clip, int at) {
        return clip != null && at < clip.getItemCount() ? clip.getItemAt(at).getUri() : null;
    }

    /** The text of an address of another app; empty, and so refused, for any other. */
    private String foreign(Uri uri) {
        return uri != null && IncomingBridge.isForeign(activity, uri) ? uri.toString() : "";
    }

    /** Line breaks stay: Rust refuses a message with more lines than fields. */
    private static String field(String text) {
        return text == null ? "" : text;
    }
}
