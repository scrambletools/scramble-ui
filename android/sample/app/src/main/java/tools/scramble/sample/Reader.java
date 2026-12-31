package tools.scramble.sample;

import android.accessibilityservice.AccessibilityService;
import android.annotation.SuppressLint;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.graphics.Rect;
import android.os.Build;
import android.util.Log;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;

import java.util.ArrayList;
import java.util.List;

/** A screen reader that says in Android's log what it finds, for test.sh to read. */
public final class Reader extends AccessibilityService {
    private final BroadcastReceiver asked = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            String name = intent.getStringExtra("name");
            for (AccessibilityNodeInfo node : nodes()) {
                if (name == null) {
                    say("reads " + name(node) + ", " + node.getClassName() + state(node));
                } else if (name.equals(name(node))) {
                    Rect at = new Rect();
                    node.getBoundsInScreen(at);
                    say("found " + name + " " + at.centerX() + " " + at.centerY());
                    if (intent.getBooleanExtra("press", false)) {
                        say("pressed " + name + " " + node.performAction(AccessibilityNodeInfo.ACTION_CLICK));
                    }
                }
            }
        }
    };

    @Override
    @SuppressLint("UnspecifiedRegisterReceiverFlag")
    protected void onServiceConnected() {
        IntentFilter filter = new IntentFilter("tools.scramble.sample.READ");
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(asked, filter, RECEIVER_EXPORTED);
        } else {
            registerReceiver(asked, filter);
        }
        say("reader ready");
    }

    @Override
    public void onAccessibilityEvent(AccessibilityEvent event) {
        AccessibilityNodeInfo node = event.getSource();
        if (node != null && event.getEventType() == AccessibilityEvent.TYPE_VIEW_HOVER_ENTER) {
            say("hovers " + name(node));
            node.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS);
        }
    }

    @Override
    public void onInterrupt() {}

    private List<AccessibilityNodeInfo> nodes() {
        List<AccessibilityNodeInfo> found = new ArrayList<>();
        AccessibilityNodeInfo root = getRootInActiveWindow();
        if (root != null) found.add(root);
        for (int index = 0; index < found.size(); index++) {
            AccessibilityNodeInfo node = found.get(index);
            for (int child = 0; child < node.getChildCount(); child++) {
                AccessibilityNodeInfo inside = node.getChild(child);
                if (inside != null) found.add(inside);
            }
        }
        return found;
    }

    private static String name(AccessibilityNodeInfo node) {
        CharSequence name = node.getContentDescription() != null ? node.getContentDescription() : node.getText();
        return String.valueOf(name);
    }

    private static String state(AccessibilityNodeInfo node) {
        return (node.isClickable() ? " clickable" : "") + (node.isEditable() ? " editable" : "");
    }

    private static void say(String what) {
        Log.i("Reader", "sample: " + what);
    }
}
