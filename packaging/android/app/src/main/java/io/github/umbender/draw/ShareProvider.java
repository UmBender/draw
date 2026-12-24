package io.github.umbender.draw;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.webkit.MimeTypeMap;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;

/**
 * Lets the app a person shares with read one file (ADR-T242-1). Not exported:
 * an address opens only with the read grant of the share intent. Serves only
 * the share folder in the cache, read-only.
 */
public final class ShareProvider extends ContentProvider {
    /** Where the files to share wait, each in a folder of its own. */
    static File folder(Context context) {
        return new File(context.getCacheDir(), "share");
    }

    /** The address of the file {@code name} in the folder {@code entry}. */
    static Uri address(Context context, String entry, String name) {
        return new Uri.Builder()
                .scheme("content")
                .authority(context.getPackageName() + ".share")
                .appendPath(entry)
                .appendPath(name)
                .build();
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (!"r".equals(mode)) {
            throw new FileNotFoundException("read-only: " + uri);
        }
        return ParcelFileDescriptor.open(find(uri), ParcelFileDescriptor.MODE_READ_ONLY);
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
        String name = uri.getLastPathSegment();
        String extension = name == null ? "" : name.substring(name.lastIndexOf('.') + 1);
        String type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension);
        return type != null ? type : "application/octet-stream";
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        throw new UnsupportedOperationException("read-only");
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("read-only");
    }

    @Override
    public int delete(Uri uri, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("read-only");
    }

    /** The file behind {@code uri}; canonical paths keep ".." and links inside the folder. */
    private File find(Uri uri) throws FileNotFoundException {
        String path = uri.getPath();
        if (path != null) {
            try {
                File root = folder(getContext()).getCanonicalFile();
                File file = new File(root, path).getCanonicalFile();
                if (file.getPath().startsWith(root.getPath() + File.separator) && file.isFile()) {
                    return file;
                }
            } catch (IOException e) {
                // Reported below, without the real path.
            }
        }
        throw new FileNotFoundException("no such file: " + uri);
    }
}
