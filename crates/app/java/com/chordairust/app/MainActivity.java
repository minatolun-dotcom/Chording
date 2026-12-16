package com.chordairust.app;

import android.app.NativeActivity;
import android.os.Build;
import android.os.Bundle;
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
    static {
        // NativeActivity loads the Rust library from the framework, which does
        // not register its JNI symbols with this class loader. Loading it here
        // too makes `nativeBack` and the AudioRecorder callbacks resolve.
        System.loadLibrary("chordai_app");
    }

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

    @Override
    public void onRequestPermissionsResult(
            int requestCode, String[] permissions, int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        AudioRecorder.onPermissionResult(requestCode, grantResults);
        TunerWeb.onPermissionResult(requestCode, grantResults);
    }

    @Override
    protected void onPause() {
        super.onPause();
        TunerWeb.onPause();
    }

    @Override
    protected void onResume() {
        super.onResume();
        TunerWeb.onResume();
    }

    @Override
    protected void onDestroy() {
        TunerWeb.destroy();
        super.onDestroy();
    }

    private void forwardBack() {
        // nativeBack() records the press and wakes the UI thread itself. A
        // replayed key event would not work: NativeActivity reads input from
        // the native queue, not from the Java view hierarchy.
        if (!nativeBack()) {
            finish();
        }
    }
}
