package com.chordairust.app;

import android.app.NativeActivity;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.KeyEvent;
import android.window.OnBackInvokedDispatcher;

/**
 * The native Chording activity.
 *
 * Android's back gesture is consumed by the platform before it reaches the
 * window, so the Rust UI never saw it. Forward every back press to Rust and
 * let it decide whether there is a screen to leave; only close the activity
 * when Rust says it is at the root.
 */
public class MainActivity extends NativeActivity {
    /** Returns true when Rust handled the back press inside the app. */
    private static native boolean nativeBack();

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            // Predictive back delivers the gesture here instead of through
            // onBackPressed on Android 13 and newer.
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                    this::forwardBack);
        }
    }

    @Override
    public void onBackPressed() {
        forwardBack();
    }

    private void forwardBack() {
        if (!nativeBack()) {
            finish();
            return;
        }
        // An Escape key event wakes the native event loop and reaches the
        // Rust UI as a normal key, unlike the consumed back gesture.
        long now = SystemClock.uptimeMillis();
        super.dispatchKeyEvent(new KeyEvent(
                now, now, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ESCAPE, 0));
        super.dispatchKeyEvent(new KeyEvent(
                now, now, KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ESCAPE, 0));
    }
}
