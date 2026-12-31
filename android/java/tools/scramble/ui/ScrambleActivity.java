package tools.scramble.ui;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ContentResolver;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.hardware.display.DisplayManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.ext.SdkExtensions;
import android.provider.MediaStore;
import android.view.Display;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;

import io.github.santuzius.icedandroid.IcedActivity;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;

/** Methods without "native" are called from Rust, on the app's own thread. */
public class ScrambleActivity extends IcedActivity {
    static native void nativePicked(String[] pairs);

    static native void nativeCreated(String[] pairs);

    static native void nativeOpened(String[] pairs);

    static native void nativeAnswered(boolean allowed);

    static native void nativeTurned(int quarters);

    static native void nativeAccent(int color);

    static native void nativeLeaving();

    static native boolean nativeAwake();

    private static final int PICK = 0x5c01;
    private static final int CREATE = 0x5c02;
    private static final int ASK = 0x5c03;

    // Android may make the activity anew while the app runs on.
    private static boolean full;
    private static boolean sideways;
    private static Boolean dark;

    private int turned = -1;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        getSystemService(DisplayManager.class).registerDisplayListener(turning, null);
        reportTurn();
        dress();
        boolean again = (getIntent().getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0;
        if (state == null && !again) {
            open(getIntent());
        }
    }

    @Override
    protected void onStart() {
        super.onStart();
        reportAccent();
    }

    @Override
    protected void onPause() {
        nativeLeaving();
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        getSystemService(DisplayManager.class).unregisterDisplayListener(turning);
        super.onDestroy();
    }

    @Override
    public void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        reportAccent();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        open(intent);
    }

    private void reportAccent() {
        nativeAccent(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
                ? getColor(android.R.color.system_accent1_500)
                : 0);
    }

    private final DisplayManager.DisplayListener turning = new DisplayManager.DisplayListener() {
        @Override
        public void onDisplayAdded(int display) {}

        @Override
        public void onDisplayRemoved(int display) {}

        @Override
        public void onDisplayChanged(int display) {
            reportTurn();
        }
    };

    @SuppressWarnings("deprecation")
    private void reportTurn() {
        Display display = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R
                ? getDisplay()
                : getWindowManager().getDefaultDisplay();
        int now = display == null ? turned : display.getRotation();
        if (now != turned) {
            turned = now;
            nativeTurned(now);
        }
    }

    @SuppressWarnings("deprecation")
    private void open(Intent intent) {
        List<Uri> files = new ArrayList<>();
        String action = intent.getAction();
        if (Intent.ACTION_VIEW.equals(action)) {
            files.add(intent.getData());
        } else if (Intent.ACTION_SEND.equals(action)) {
            files.add(intent.getParcelableExtra(Intent.EXTRA_STREAM));
        } else if (Intent.ACTION_SEND_MULTIPLE.equals(action)) {
            List<Uri> several = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if (several != null) {
                files.addAll(several);
            }
        }
        // A file's own path could name one of this app's private files.
        files.removeIf(file -> file == null || ContentResolver.SCHEME_FILE.equals(file.getScheme()));
        report(files, ScrambleActivity::nativeOpened);
    }

    /** Another app may take long to name its files, so not on the interface's thread. */
    private void report(List<Uri> files, Consumer<String[]> to) {
        if (files.isEmpty()) {
            to.accept(new String[0]);
            return;
        }
        new Thread(() -> to.accept(Files.pairs(getApplicationContext(), files))).start();
    }

    void pickFiles(String[] types, boolean several) {
        runOnUiThread(() -> show(PICK, documents(types, several)));
    }

    void pickPhotos(String type, boolean several) {
        runOnUiThread(() -> showPhotos(type, several));
    }

    void pickPhotosOrFiles(String type, String[] types, boolean several, String[] words) {
        runOnUiThread(() -> new AlertDialog.Builder(this, isDark()
                        ? android.R.style.Theme_DeviceDefault_Dialog_Alert
                        : android.R.style.Theme_DeviceDefault_Light_Dialog_Alert)
                .setItems(new String[] {words[0], words[1]}, (dialog, choice) -> {
                    if (choice == 0) {
                        showPhotos(type, several);
                    } else {
                        show(PICK, documents(types, several));
                    }
                })
                .setNegativeButton(words[2], (dialog, button) -> nativePicked(new String[0]))
                .setOnCancelListener(dialog -> nativePicked(new String[0]))
                .show());
    }

    void createFile(String name, String type) {
        runOnUiThread(() -> show(CREATE, new Intent(Intent.ACTION_CREATE_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType(type)
                .putExtra(Intent.EXTRA_TITLE, name)));
    }

    private void showPhotos(String type, boolean several) {
        String[] types = "*/*".equals(type) ? new String[] {"image/*", "video/*"} : new String[] {type};
        show(PICK, photoPicker(type, several), gallery(type, several), documents(types, several));
    }

    /** Shows the first of `pickers` that the device has. */
    private void show(int request, Intent... pickers) {
        for (Intent picker : pickers) {
            if (picker == null) {
                continue;
            }
            try {
                startActivityForResult(picker, request);
                return;
            } catch (ActivityNotFoundException ignored) {
            }
        }
        answer(request, new ArrayList<>());
    }

    private void answer(int request, List<Uri> files) {
        report(files, request == PICK
                ? ScrambleActivity::nativePicked
                : ScrambleActivity::nativeCreated);
    }

    private static Intent photoPicker(String type, boolean several) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            return null;
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU
                && SdkExtensions.getExtensionVersion(Build.VERSION_CODES.R) < 2) {
            return null;
        }
        Intent picker = new Intent(MediaStore.ACTION_PICK_IMAGES);
        if (!"*/*".equals(type)) {
            picker.setType(type);
        }
        if (several) {
            picker.putExtra(MediaStore.EXTRA_PICK_IMAGES_MAX, MediaStore.getPickImagesMaxLimit());
        }
        return picker;
    }

    private static Intent gallery(String type, boolean several) {
        if ("*/*".equals(type)) {
            return null;
        }
        Uri from = type.startsWith("video/")
                ? MediaStore.Video.Media.EXTERNAL_CONTENT_URI
                : MediaStore.Images.Media.EXTERNAL_CONTENT_URI;
        return new Intent(Intent.ACTION_PICK)
                .setDataAndType(from, type)
                .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, several);
    }

    private static Intent documents(String[] types, boolean several) {
        return new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("*/*")
                .putExtra(Intent.EXTRA_MIME_TYPES, types)
                .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, several);
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != PICK && request != CREATE) {
            return;
        }
        List<Uri> files = new ArrayList<>();
        if (result == Activity.RESULT_OK && data != null) {
            ClipData several = data.getClipData();
            if (several != null) {
                for (int index = 0; index < several.getItemCount(); index++) {
                    files.add(several.getItemAt(index).getUri());
                }
            } else {
                files.add(data.getData());
            }
        }
        files.removeIf(file -> file == null);
        answer(request, files);
    }

    boolean allowed(String[] permissions) {
        for (String permission : permissions) {
            if (checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) {
                return false;
            }
        }
        return true;
    }

    /** As `Permission` in Rust: 0 is allowed, 1 refused and 2 not asked. */
    int permission(String[] permissions) {
        if (allowed(permissions)) {
            return 0;
        }
        for (String permission : permissions) {
            boolean missing = checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED;
            if (missing && (refused().getBoolean(permission, false)
                    || shouldShowRequestPermissionRationale(permission))) {
                return 1;
            }
        }
        return 2;
    }

    /** Android does not tell a refusal for good from a question not asked. */
    private SharedPreferences refused() {
        return getSharedPreferences("refused-permissions", MODE_PRIVATE);
    }

    void ask(String[] permissions) {
        runOnUiThread(() -> {
            if (allowed(permissions)) {
                nativeAnswered(true);
            } else {
                requestPermissions(permissions, ASK);
            }
        });
    }

    @Override
    public void onRequestPermissionsResult(int request, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(request, permissions, results);
        if (request != ASK) {
            return;
        }
        SharedPreferences.Editor refused = refused().edit();
        for (int index = 0; index < permissions.length; index++) {
            refused.putBoolean(
                    permissions[index], results[index] != PackageManager.PERMISSION_GRANTED);
        }
        refused.apply();
        nativeAnswered(permissions.length > 0 && allowed(permissions));
    }

    void openLink(String address) {
        runOnUiThread(() -> {
            try {
                startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(address)));
            } catch (ActivityNotFoundException ignored) {
            }
        });
    }

    void keepScreenOn() {
        runOnUiThread(this::dress);
    }

    void dress(boolean full, boolean sideways, boolean dark) {
        runOnUiThread(() -> {
            ScrambleActivity.full = full;
            ScrambleActivity.sideways = sideways;
            ScrambleActivity.dark = dark;
            dress();
        });
    }

    private boolean isDark() {
        int night = getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return dark != null ? dark : night == Configuration.UI_MODE_NIGHT_YES;
    }

    private void dress() {
        if (nativeAwake()) {
            getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        } else {
            getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        }
        setRequestedOrientation(sideways
                ? ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
                : ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED);
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            dressBefore11();
            return;
        }
        WindowInsetsController bars = getWindow().getInsetsController();
        if (bars == null) {
            return;
        }
        bars.setSystemBarsBehavior(
                WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
        if (full) {
            bars.hide(WindowInsets.Type.systemBars());
        } else {
            bars.show(WindowInsets.Type.systemBars());
        }
        int light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
        bars.setSystemBarsAppearance(isDark() ? 0 : light, light);
    }

    @SuppressWarnings("deprecation")
    private void dressBefore11() {
        int flags = View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION;
        if (full) {
            flags |= View.SYSTEM_UI_FLAG_FULLSCREEN
                    | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                    | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;
        } else {
            flags |= View.SYSTEM_UI_FLAG_LAYOUT_STABLE;
        }
        if (!isDark()) {
            flags |= View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
                    | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
        }
        getWindow().getDecorView().setSystemUiVisibility(flags);
    }
}
