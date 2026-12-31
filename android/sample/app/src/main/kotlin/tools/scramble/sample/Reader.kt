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
    private var last: AccessibilityNodeInfo? = null
    private val asked = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.getBooleanExtra("focus", false)) {
                val root = rootInActiveWindow
                val found = findFocus(AccessibilityNodeInfo.FOCUS_ACCESSIBILITY)
                var acts = ""
                if (found != null) for (action in found.actionList) acts += " " + action.id
                say("now active " + root?.windowId + " " + root?.packageName + " focus " + found?.let { name(it) + " in " + it.windowId + acts })
                val within = root?.findFocus(AccessibilityNodeInfo.FOCUS_ACCESSIBILITY)
                say("now within " + within?.let { name(it) + " in " + it.windowId })
                for (window in windows) say("now window " + window.id + " active " + window.isActive + " focused " + window.isFocused + " reader " + window.isAccessibilityFocused + " " + window.title)
                last?.let { say("now last " + name(it) + " refreshed " + it.refresh() + " focused " + it.isAccessibilityFocused) }
                if (intent.getBooleanExtra("press", false)) say("now pressed " + found?.performAction(AccessibilityNodeInfo.ACTION_CLICK))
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
        if (android.provider.Settings.Global.getInt(contentResolver, "sample_windows", 1) == 0) {
            val info = serviceInfo
            info.flags = info.flags and android.accessibilityservice.AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS.inv()
            serviceInfo = info
            say("without windows")
        }
        say("reader ready")
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent) {
        say("event " + AccessibilityEvent.eventTypeToString(event.eventType) + " " + event.windowId + " " + event.packageName)
        val node = event.source ?: return
        if (event.eventType == AccessibilityEvent.TYPE_VIEW_HOVER_ENTER) {
            say("hovers " + name(node))
            var target = node
            while (AccessibilityAction.ACTION_CLICK !in target.actionList) target = target.parent ?: break
            say("focus " + name(target) + " " + target.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS))
            last = target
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
