package tools.scramble.ui

import android.app.NativeActivity
import android.content.DialogInterface
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.hardware.display.DisplayManager
import android.os.Build
import android.os.Bundle
import android.view.SurfaceHolder
import android.view.WindowInsets
import android.window.OnBackInvokedDispatcher

/** Android tells an app some things only through a class of its own. This one passes them on to Rust, in `src/mobile/android`. */
open class ScrambleActivity :
    NativeActivity(),
    DisplayManager.DisplayListener,
    DialogInterface.OnClickListener,
    DialogInterface.OnCancelListener {

    override fun onCreate(state: Bundle?) {
        // NativeActivity loads the library too, but only this lets Kotlin find the functions in it.
        val about = packageManager.getActivityInfo(componentName, PackageManager.GET_META_DATA).metaData
        System.loadLibrary(about.getString(META_DATA_LIB_NAME, "main"))
        super.onCreate(state)
        window.decorView.setOnApplyWindowInsetsListener { view, insets ->
            covered(insets)
            view.onApplyWindowInsets(insets)
        }
        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT) { back() }
        }
        getSystemService(DisplayManager::class.java).registerDisplayListener(this, null)
        created(Keyboard(this), state == null)
    }

    override fun onDestroy() {
        getSystemService(DisplayManager::class.java).unregisterDisplayListener(this)
        gone()
        super.onDestroy()
    }

    override fun onStart() {
        super.onStart()
        seen(true)
    }

    override fun onPause() {
        leaving()
        super.onPause()
    }

    override fun onStop() {
        seen(false)
        super.onStop()
    }

    override fun onConfigurationChanged(config: Configuration) {
        super.onConfigurationChanged(config)
        configured(config)
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        sized(width, height)
        super.surfaceChanged(holder, format, width, height)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        opened(intent)
    }

    override fun onActivityResult(request: Int, result: Int, data: Intent?) = answered(request, result, data)

    override fun onRequestPermissionsResult(request: Int, permissions: Array<String>, results: IntArray) =
        allowed(request, permissions, results)

    override fun onDisplayChanged(display: Int) = turned()
    override fun onDisplayAdded(display: Int) = Unit
    override fun onDisplayRemoved(display: Int) = Unit

    override fun onClick(dialog: DialogInterface, choice: Int) = chosen(choice)
    override fun onCancel(dialog: DialogInterface) = chosen(DialogInterface.BUTTON_NEGATIVE)

    private external fun created(keyboard: Keyboard, first: Boolean)
    private external fun gone()
    private external fun covered(insets: WindowInsets)
    private external fun back()
    private external fun seen(now: Boolean)
    private external fun leaving()
    private external fun configured(config: Configuration)
    private external fun sized(width: Int, height: Int)
    private external fun opened(intent: Intent)
    private external fun answered(request: Int, result: Int, data: Intent?)
    private external fun allowed(request: Int, permissions: Array<String>, results: IntArray)
    private external fun turned()
    private external fun chosen(choice: Int)
}
