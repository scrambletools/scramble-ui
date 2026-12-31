package tools.scramble.sample

import android.accessibilityservice.AccessibilityService
import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Rect
import android.os.Build
import android.util.Log
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction

/** A screen reader that says in Android's log what it finds, for test.sh to read. */
class Reader : AccessibilityService() {
    private val asked = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.getBooleanExtra("focus", false)) {
                val root = rootInActiveWindow
                val found = findFocus(AccessibilityNodeInfo.FOCUS_ACCESSIBILITY)
                say("now " + root?.windowId + " " + root?.packageName + " focus " + found?.let { name(it) + " " + it.windowId + " " + it.actionList })
                return
            }
            rootInActiveWindow?.let { read(it, intent.getStringExtra("name"), intent.getBooleanExtra("press", false)) }
        }
    }

    @SuppressLint("UnspecifiedRegisterReceiverFlag")
    override fun onServiceConnected() {
        val filter = IntentFilter("tools.scramble.sample.READ")
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(asked, filter, RECEIVER_EXPORTED)
        } else {
            registerReceiver(asked, filter)
        }
        say("reader ready")
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent) {
        say("event " + AccessibilityEvent.eventTypeToString(event.eventType) + " " + event.windowId + " " + event.packageName)
        val node = event.source ?: return
        if (event.eventType == AccessibilityEvent.TYPE_VIEW_HOVER_ENTER) {
            say("hovers " + name(node))
            say("focus " + node.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS))
            val found = rootInActiveWindow?.findFocus(AccessibilityNodeInfo.FOCUS_ACCESSIBILITY)
            say("focused " + found)
        }
    }

    override fun onInterrupt() {}

    private fun read(node: AccessibilityNodeInfo, wanted: String?, press: Boolean) {
        val name = name(node)
        if (wanted == null) {
            val clickable = if (AccessibilityAction.ACTION_CLICK in node.actionList) " clickable" else ""
            val editable = if (node.isEditable) " editable" else ""
            say("reads " + name + ", " + node.className + clickable + editable)
        } else if (wanted.equals(name)) {
            val at = Rect()
            node.getBoundsInScreen(at)
            say("found " + name + " " + at.centerX() + " " + at.centerY())
            if (press) say("pressed " + name + " " + node.performAction(AccessibilityNodeInfo.ACTION_CLICK))
        }
        for (index in 0 until node.childCount) {
            node.getChild(index)?.let { read(it, wanted, press) }
        }
    }

    private fun name(node: AccessibilityNodeInfo) = "" + (node.contentDescription ?: node.text)

    private fun say(what: String) {
        Log.i("Reader", "sample: " + what)
    }
}
