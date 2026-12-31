package io.github.umbender.draw;

import android.app.NativeActivity;
import android.content.Context;
import android.content.Intent;
import android.content.res.Configuration;
import android.os.Build;
import android.os.Bundle;
import android.text.Editable;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

/**
 * NativeActivity plus a soft keyboard: a 1x1 view owns the input connection and
 * forwards every edit to Rust, which registers the native methods
 * (ADR-T236-1). Files leave the app through FileBridge. Stock SDK only.
 */
public final class DrawActivity extends NativeActivity {
    /** Wait before asking once more, when the view was not ready to be served. */
    private static final long SHOW_RETRY_MS = 100;

    /** Made before Rust starts, which may send a file at any time. */
    private final FileBridge files = new FileBridge(this);

    /** Made before Rust starts, as {@link #files}. */
    private final PdfBridge pdf = new PdfBridge(this);

    /** Made before Rust starts, as {@link #files}. */
    private final ImageBridge images = new ImageBridge(this);

    /** Made before Rust starts, as {@link #files}. */
    private final ClipboardBridge clipboard = new ClipboardBridge(this);

    /** Files that other apps open or share with draw (ADR-T264-1). */
    private final IncomingBridge incoming = new IncomingBridge(this);
    private final SessionBridge sessions = new SessionBridge(this);

    /** Called by Rust: describes the clip without reading it. */
    String clipInfo() {
        return clipboard.info();
    }

    /** Called by Rust for Paste: the text of the clip, or null. */
    String clipText() {
        return clipboard.text();
    }

    /** Called by Rust when shapes with text are copied. */
    void setClipText(String text) {
        clipboard.setText(text);
    }

    private ImeView imeView;
    private boolean imeWanted;
    private int imeBottomPx;

    private static native void nativeImeCommit(String text);

    private static native void nativeImeCompose(String text);

    private static native void nativeImeFinishComposing();

    private static native void nativeImeDelete(int before, int after);

    private static native void nativeImeKey(int action, int keyCode, int metaState);

    private static native void nativeImeInset(int bottomPx);

    private static native void nativeHardwareKeyboard(boolean attached);

    /** How the file request {@code id} ended; from any thread. */
    static native void nativeFileResult(long id, int outcome, String text);

    /** How the opening or a page of the PDF {@code doc} ended; from any thread. */
    static native void nativePdfResult(long doc, int outcome, String text);

    /** How the image request {@code id} ended; from any thread. */
    static native void nativeImageResult(long id, int outcome, String text);

    /** How the copy {@code id} of a file of another app ended; from any thread. */
    static native void nativeIncoming(long id, int outcome, String text);

    /** A message of a study session; pdfOutcome is -1 when it lends no PDF. */
    static native void nativeSession(long id, int version, int pdfOutcome, String pdfText,
            String fields);

    /** The end of a write to an address; the error is empty when it was written. */
    static native void nativeSessionWritten(long id, String error);

    /** The size to bring an image to, {@code width << 32 | height}; 0 for none. */
    static native long nativeImageTarget(int width, int height);

    /** draw is running and another app gives it a file. */
    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        incoming.take(intent);
        sessions.take(intent);
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        // Loads libdraw.so, which registers the native methods.
        super.onCreate(savedInstanceState);
        // An activity that is made again has the intent it already served.
        if (savedInstanceState == null) {
            incoming.take(getIntent());
            sessions.take(getIntent());
        }
        imeView = new ImeView(this);
        addContentView(imeView, new ViewGroup.LayoutParams(1, 1));
        getWindow().getDecorView().setOnApplyWindowInsetsListener((view, insets) -> {
            reportInset(insets);
            return view.onApplyWindowInsets(insets);
        });
        reportKeyboard(getResources().getConfiguration());
    }

    /** The manifest handles a keyboard attached or removed here. */
    @Override
    public void onConfigurationChanged(Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        reportKeyboard(newConfig);
    }

    /** Shortcuts show only while a hardware keyboard can be typed on. */
    private void reportKeyboard(Configuration config) {
        nativeHardwareKeyboard(config.keyboard == Configuration.KEYBOARD_QWERTY
                && config.hardKeyboardHidden == Configuration.HARDKEYBOARDHIDDEN_NO);
    }

    /** Called from Rust on the app thread. */
    void setImeVisible(boolean visible) {
        runOnUiThread(() -> {
            InputMethodManager imm = inputMethodManager();
            if (visible) {
                imeView.requestFocus();
                if (!imeWanted) {
                    imm.restartInput(imeView);
                }
                imeWanted = true;
                if (!imm.showSoftInput(imeView, 0)) {
                    imeView.postDelayed(() -> {
                        if (imeWanted) {
                            inputMethodManager().showSoftInput(imeView, 0);
                        }
                    }, SHOW_RETRY_MS);
                }
            } else {
                imeWanted = false;
                imm.hideSoftInputFromWindow(imeView.getWindowToken(), 0);
            }
        });
    }

    /** Called from Rust on the app thread, after the text changed by other means. */
    void restartIme() {
        runOnUiThread(() -> inputMethodManager().restartInput(imeView));
    }

    /** Called from Rust on the app thread for Back on the bare canvas. */
    void leave() {
        runOnUiThread(() -> moveTaskToBack(true));
    }

    /** Called from Rust on the app thread; ends in nativeFileResult (ADR-T242-1). */
    void sendFile(long id, int target, String path, String name, String mime) {
        files.send(id, target, path, name, mime);
    }

    /** Called from Rust on the app thread; ends in nativePdfResult (ADR-T253-1). */
    void openPdf(long doc, String folder) {
        pdf.open(doc, folder);
    }

    /** Called from Rust on the app thread; ends in nativePdfResult (ADR-T264-1). */
    void openPdfFile(long doc, String folder, String name) {
        pdf.openFile(doc, folder, name);
    }

    /** Called from Rust on the app thread; ends in nativeImageResult (ADR-T264-1). */
    void convertImage(long id, String folder, String name) {
        images.convertFile(id, folder, name);
    }

    /** Called from Rust on the app thread; ends in nativeSessionWritten (ADR-T232-1). */
    void writeAddress(long id, String from, String to) {
        sessions.write(id, from, to);
    }

    /** Called from Rust on the app thread; ends in nativePdfResult (ADR-T253-1). */
    void renderPdfPage(long doc, int page, int width, int height, String path) {
        pdf.renderPage(doc, page, width, height, path);
    }

    /** Called from Rust on the app thread; gives no result. */
    void closePdf(long doc) {
        pdf.closePdf(doc);
    }

    /** Called from Rust on the app thread; ends in nativeImageResult (ADR-T258-1). */
    void pickImage(long id, int source, String folder) {
        images.pick(id, source, folder);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        files.onActivityResult(requestCode, resultCode, data);
        pdf.onActivityResult(requestCode, resultCode, data);
        images.onActivityResult(requestCode, resultCode, data);
    }

    @Override
    protected void onDestroy() {
        files.close();
        pdf.close();
        images.close();
        incoming.close();
        sessions.close();
        super.onDestroy();
    }

    private InputMethodManager inputMethodManager() {
        return (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
    }

    private void reportInset(WindowInsets insets) {
        int bottom = imeBottom(insets);
        if (bottom != imeBottomPx) {
            imeBottomPx = bottom;
            nativeImeInset(bottom);
        }
    }

    @SuppressWarnings("deprecation") // The only source before API 30.
    private static int imeBottom(WindowInsets insets) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            return insets.getInsets(WindowInsets.Type.ime()).bottom;
        }
        return Math.max(0, insets.getSystemWindowInsetBottom() - insets.getStableInsetBottom());
    }

    /** The invisible focus target of the keyboard. */
    private static final class ImeView extends View {
        ImeView(Context context) {
            super(context);
            setFocusable(true);
            setFocusableInTouchMode(true);
        }

        @Override
        public boolean onCheckIsTextEditor() {
            return true;
        }

        @Override
        public InputConnection onCreateInputConnection(EditorInfo info) {
            info.inputType = InputType.TYPE_CLASS_TEXT
                    | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                    | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                    | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD;
            info.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI
                    | EditorInfo.IME_FLAG_NO_FULLSCREEN
                    | EditorInfo.IME_FLAG_NO_ENTER_ACTION;
            info.initialSelStart = 0;
            info.initialSelEnd = 0;
            return new ImeConnection(this);
        }
    }

    /**
     * Forwards edits to Rust. The base class keeps the text typed since the last
     * restart, so the keyboard can read it back; its caret is always at the end.
     */
    private static final class ImeConnection extends BaseInputConnection {
        ImeConnection(View view) {
            super(view, true);
        }

        @Override
        public boolean commitText(CharSequence text, int newCursorPosition) {
            nativeImeCommit(text.toString());
            return super.commitText(text, 1);
        }

        @Override
        public boolean setComposingText(CharSequence text, int newCursorPosition) {
            nativeImeCompose(text.toString());
            return super.setComposingText(text, 1);
        }

        @Override
        public boolean finishComposingText() {
            nativeImeFinishComposing();
            return super.finishComposingText();
        }

        /** Takes text typed earlier back into the composition, when it ends at the caret. */
        @Override
        public boolean setComposingRegion(int start, int end) {
            Editable text = getEditable();
            int from = Math.max(0, Math.min(start, end));
            int to = Math.max(start, end);
            if (text == null || to != text.length() || from >= to) {
                return false;
            }
            String region = text.subSequence(from, to).toString();
            nativeImeFinishComposing();
            nativeImeDelete(region.codePointCount(0, region.length()), 0);
            nativeImeCompose(region);
            return super.setComposingRegion(from, to);
        }

        /** The canvas owns the caret, so the keyboard cannot move it. */
        @Override
        public boolean setSelection(int start, int end) {
            return false;
        }

        @Override
        public boolean deleteSurroundingText(int before, int after) {
            nativeImeDelete(Math.max(0, before), Math.max(0, after));
            return super.deleteSurroundingText(before, after);
        }

        @Override
        public boolean deleteSurroundingTextInCodePoints(int before, int after) {
            nativeImeDelete(Math.max(0, before), Math.max(0, after));
            return super.deleteSurroundingTextInCodePoints(before, after);
        }

        @Override
        public boolean performEditorAction(int action) {
            return commitText("\n", 1);
        }

        @Override
        public boolean sendKeyEvent(KeyEvent event) {
            nativeImeKey(event.getAction(), event.getKeyCode(), event.getMetaState());
            Editable text = getEditable();
            if (event.getAction() == KeyEvent.ACTION_DOWN && text != null && text.length() > 0) {
                if (event.getKeyCode() == KeyEvent.KEYCODE_DEL) {
                    int last = Character.offsetByCodePoints(text, text.length(), -1);
                    text.delete(last, text.length());
                } else {
                    text.clear();
                }
            }
            return true;
        }
    }
}
