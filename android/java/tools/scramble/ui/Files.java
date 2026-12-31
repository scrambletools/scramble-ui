package tools.scramble.ui;

import android.content.ContentResolver;
import android.content.Context;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.util.Log;
import java.util.List;

final class Files {
    static int open(Context context, String address, boolean write) {
        try {
            ParcelFileDescriptor file = context.getContentResolver()
                    .openFileDescriptor(Uri.parse(address), write ? "wt" : "r");
            return file == null ? -1 : file.detachFd();
        } catch (java.io.IOException | RuntimeException error) {
            Log.w("scramble-ui", "a file did not open", error);
            return -1;
        }
    }

    static String[] pairs(Context context, List<Uri> files) {
        String[] pairs = new String[files.size() * 2];
        for (int index = 0; index < files.size(); index++) {
            pairs[2 * index] = files.get(index).toString();
            pairs[2 * index + 1] = name(context, files.get(index));
        }
        return pairs;
    }

    private static String name(Context context, Uri file) {
        if (!ContentResolver.SCHEME_CONTENT.equals(file.getScheme())) {
            return null;
        }
        String[] columns = {OpenableColumns.DISPLAY_NAME};
        try (Cursor cursor = context.getContentResolver().query(file, columns, null, null, null)) {
            return cursor != null && cursor.moveToFirst() ? cursor.getString(0) : null;
        } catch (RuntimeException error) {
            return null;
        }
    }
}
