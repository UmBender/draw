package io.github.umbender.draw;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import java.io.File;
import java.io.FileNotFoundException;

/**
 * Lets the camera app write the photo of one request (ADR-T258-1). Not
 * exported: an address opens only with the grant of the capture intent. An
 * address is the number of a request, and opens the file {@code original} in
 * the folder Rust made for it.
 */
public final class CameraProvider extends ContentProvider {
    /** The address of the photo of the request {@code id}. */
    static Uri address(Context context, long id) {
        return new Uri.Builder()
                .scheme("content")
                .authority(context.getPackageName() + ".camera")
                .appendPath(Long.toString(id))
                .build();
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        return ParcelFileDescriptor.open(find(uri), ParcelFileDescriptor.parseMode(mode));
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] selectionArgs,
            String sortOrder) {
        String[] columns = projection != null
                ? projection
                : new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
        MatrixCursor cursor = new MatrixCursor(columns, 1);
        File file;
        try {
            file = find(uri);
        } catch (FileNotFoundException e) {
            return cursor;
        }
        // A column we do not know stays null.
        Object[] row = new Object[columns.length];
        for (int i = 0; i < columns.length; i++) {
            if (OpenableColumns.DISPLAY_NAME.equals(columns[i])) {
                row[i] = file.getName();
            } else if (OpenableColumns.SIZE.equals(columns[i])) {
                row[i] = file.length();
            }
        }
        cursor.addRow(row);
        return cursor;
    }

    @Override
    public String getType(Uri uri) {
        return "image/jpeg";
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        throw new UnsupportedOperationException("one file only");
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("one file only");
    }

    @Override
    public int delete(Uri uri, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("one file only");
    }

    /** The file behind {@code uri}; only digits name a folder, so none leads outside. */
    private File find(Uri uri) throws FileNotFoundException {
        Context context = getContext();
        String id = uri.getLastPathSegment();
        if (id != null && id.matches("[0-9]+") && uri.getPathSegments().size() == 1) {
            // The two roots of AndroidPaths, the one it prefers first.
            File[] roots = {context.getExternalFilesDir(null), context.getFilesDir()};
            for (File root : roots) {
                if (root == null) {
                    continue;
                }
                File folder = new File(new File(root, "cache/images"), id);
                if (folder.isDirectory()) {
                    return new File(folder, "original");
                }
            }
        }
        throw new FileNotFoundException("no such file: " + uri);
    }
}
