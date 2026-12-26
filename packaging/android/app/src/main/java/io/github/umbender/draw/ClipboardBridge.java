package io.github.umbender.draw;

import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.Context;

/**
 * The clipboard of Android for Rust (ADR-T261-1). Only text() reads the
 * content, which makes Android show its notice; info() reads the description.
 */
final class ClipboardBridge {
    /** Marks the text of shapes copied in draw. */
    private static final String LABEL = "draw";

    private final Context context;

    ClipboardBridge(Context context) {
        this.context = context;
    }

    /** The clip as {@code kind own stamp}, read by ClipInfo::parse. */
    String info() {
        ClipDescription clip = manager().getPrimaryClipDescription();
        if (clip == null) {
            return "empty 0 0";
        }
        String kind;
        if (clip.hasMimeType("image/*")) {
            kind = "image";
        } else if (clip.hasMimeType(ClipDescription.MIMETYPE_TEXT_PLAIN)
                || clip.hasMimeType(ClipDescription.MIMETYPE_TEXT_HTML)) {
            kind = "text";
        } else {
            kind = "other";
        }
        CharSequence label = clip.getLabel();
        boolean own = label != null && LABEL.contentEquals(label);
        return kind + (own ? " 1 " : " 0 ") + clip.getTimestamp();
    }

    /** The text of the clip, or null. Only for Paste. */
    String text() {
        ClipData clip = manager().getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) {
            return null;
        }
        CharSequence text = clip.getItemAt(0).getText();
        return text == null ? null : text.toString();
    }

    void setText(String text) {
        manager().setPrimaryClip(ClipData.newPlainText(LABEL, text));
    }

    private ClipboardManager manager() {
        return context.getSystemService(ClipboardManager.class);
    }
}
