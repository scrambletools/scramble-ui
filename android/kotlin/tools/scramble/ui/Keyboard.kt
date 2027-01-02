package tools.scramble.ui

import android.content.Context
import android.graphics.Rect
import android.text.Editable
import android.text.TextUtils
import android.view.ActionMode
import android.view.KeyEvent
import android.view.Menu
import android.view.MenuItem
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager

/** Takes what the keyboard types, which Android gives only to a view of the app's own. It is never seen. */
class Keyboard(context: Context) : View(context), Runnable {
    override fun onCheckIsTextEditor() = true
    private fun look(what: String) { android.util.Log.i("Sample", "sample: ic " + what) }
    override fun onCreateInputConnection(info: EditorInfo) = Typing().also {
        it.number = started(info, it.editable)
        look("created " + it.number + " text " + it.editable)
    }
    override fun run() = later()

    /** Gboard would undo and redo by itself, so a shortcut goes past it, except for the change of language. */
    override fun onKeyPreIme(code: Int, event: KeyEvent): Boolean {
        look("preime " + event)
        val shortcut = (event.isCtrlPressed || event.isMetaPressed) && !KeyEvent.isModifierKey(code)
        if (!shortcut || code == KeyEvent.KEYCODE_SPACE) return super.onKeyPreIme(code, event)
        context.getSystemService(InputMethodManager::class.java).dispatchKeyEventFromInputMethod(this, event)
        return true
    }

    /** The keyboard changes a copy of the text around the cursor; Rust finds what changed and types that. */
    inner class Typing : BaseInputConnection(this, true) {
        var number = 0
        private var batches = 0

        private fun told(done: Boolean): Boolean {
            look("told " + number + " batches " + batches + " text " + editable)
            if (batches == 0) typed(number, editable)
            return done
        }

        override fun beginBatchEdit(): Boolean {
            batches++
            look("begin " + number)
            return super.beginBatchEdit()
        }

        override fun endBatchEdit(): Boolean {
            if (batches > 0) batches--
            look("end " + number)
            return told(super.endBatchEdit())
        }

        override fun commitText(text: CharSequence?, cursor: Int) =
            if (TextUtils.equals(text, "\n")) performEditorAction(0) else told(super.commitText(text, cursor))
        override fun setComposingText(text: CharSequence?, cursor: Int) = told(super.setComposingText(text, cursor))
        override fun finishComposingText() = told(super.finishComposingText())
        override fun setSelection(start: Int, end: Int) = told(super.setSelection(start, end))
        override fun deleteSurroundingText(before: Int, after: Int) = told(super.deleteSurroundingText(before, after))
        override fun deleteSurroundingTextInCodePoints(before: Int, after: Int) =
            told(super.deleteSurroundingTextInCodePoints(before, after))

        override fun closeConnection() {
            look("closed " + number)
            ended(number)
            super.closeConnection()
        }

        override fun performContextMenuAction(id: Int) = edit(id) || super.performContextMenuAction(id)
        override fun sendKeyEvent(event: KeyEvent): Boolean {
            look("sent " + number + " " + event)
            val down = event.action == KeyEvent.ACTION_DOWN
            return when (event.keyCode) {
                KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> !down || performEditorAction(0)
                KeyEvent.KEYCODE_DEL -> if (down && erased(editable)) told(true) else super.sendKeyEvent(event)
                else -> super.sendKeyEvent(event)
            }
        }

        override fun performEditorAction(action: Int): Boolean {
            super.finishComposingText()
            entered(number, editable)
            return true
        }
    }

    /** Android's own menu to cut, copy and paste, at a place in the window. */
    inner class TextMenu(private val selected: Boolean, private val x: Int, private val y: Int) : ActionMode.Callback2() {
        override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean {
            fill(menu, selected)
            return true
        }

        override fun onPrepareActionMode(mode: ActionMode, menu: Menu) = false
        override fun onActionItemClicked(mode: ActionMode, item: MenuItem) = edit(item.itemId).also { mode.finish() }
        override fun onDestroyActionMode(mode: ActionMode) = closed(mode)
        override fun onGetContentRect(mode: ActionMode, view: View, place: Rect) = place.set(x, y - 1, x + 1, y)
    }

    private external fun started(info: EditorInfo, text: Editable?): Int
    private external fun ended(number: Int)
    private external fun typed(number: Int, text: Editable?)
    private external fun erased(text: Editable?): Boolean
    private external fun entered(number: Int, text: Editable?)
    private external fun edit(item: Int): Boolean
    private external fun later()
    private external fun fill(menu: Menu, selected: Boolean)
    private external fun closed(mode: ActionMode)
}
