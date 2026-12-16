package com.chordairust.app;

import android.Manifest;
import android.app.Activity;
import android.content.Context;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.PixelFormat;
import android.net.Uri;
import android.view.Gravity;
import android.view.View;
import android.view.WindowManager;
import android.webkit.PermissionRequest;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

/**
 * Hosts the open-guitar-tuner web app inside the activity as a WebView.
 *
 * The tuner is the complete web app from web/tuner/, copied into the app's
 * files directory by Rust. It is served from a secure local origin
 * (https://appassets.androidplatform.net) by intercepting requests here, so
 * the browser microphone API works the same way it does on a normal HTTPS
 * page. It lives in its own overlay window above the native activity, because
 * the native UI renders straight to the activity window surface. The overlay
 * covers only the tuner page area above the native bottom navigation, so the
 * rest of Chording stays a normal Rust/egui UI.
 */
public final class TunerWeb {
    private static final String ORIGIN = "https://appassets.androidplatform.net";
    private static final int REQUEST_CODE = 0x5457;
    private static final String BACKGROUND = "#0A1618";

    private static Activity activity;
    private static WindowManager windowManager;
    private static WebView webView;
    private static WindowManager.LayoutParams layout;
    private static String webRoot;
    private static PermissionRequest pendingPermission;
    private static boolean visible;

    private TunerWeb() {
    }

    /** Show the tuner WebView over the content area, below the status bar. */
    public static void show(Activity host, String root, int topPx, int heightPx) {
        activity = host;
        webRoot = root;
        if (windowManager == null) {
            windowManager = (WindowManager) host.getSystemService(Context.WINDOW_SERVICE);
        }
        int top = Math.max(0, topPx);
        int height = Math.max(1, heightPx);

        if (webView == null) {
            webView = create(host);
            layout = new WindowManager.LayoutParams(
                    WindowManager.LayoutParams.MATCH_PARENT,
                    height,
                    WindowManager.LayoutParams.TYPE_APPLICATION_PANEL,
                    WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                            | WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL
                            | WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED,
                    PixelFormat.TRANSLUCENT);
            layout.gravity = Gravity.TOP | Gravity.START;
            layout.x = 0;
            layout.y = top;
            layout.token = host.getWindow().getDecorView().getWindowToken();
            layout.setTitle("ChordingTuner");
            windowManager.addView(webView, layout);
            visible = true;
            webView.loadUrl(ORIGIN + "/");
        } else {
            layout.y = top;
            layout.height = height;
            windowManager.updateViewLayout(webView, layout);
        }
    }

    /** Hide the tuner and stop its microphone before the user leaves the page. */
    public static void hide(Activity host) {
        if (webView == null) {
            return;
        }
        if (visible) {
            visible = false;
            // Use the page's own Stop control so its state resets cleanly, then
            // let its pagehide handler release any remaining audio resources.
            webView.evaluateJavascript(
                    "(function(){var b=document.getElementById('powerBtn');"
                            + "if(b&&b.textContent.trim()==='Stop')b.click();"
                            + "window.dispatchEvent(new Event('pagehide'));})();",
                    null);
        }
        PermissionRequest pending = pendingPermission;
        pendingPermission = null;
        if (pending != null) {
            deny(pending);
        }
        if (windowManager != null) {
            try {
                windowManager.removeViewImmediate(webView);
            } catch (RuntimeException ignored) {
                // Already removed.
            }
        }
        webView.destroy();
        webView = null;
        layout = null;
    }

    /** Stop tuning when the whole activity goes to the background. */
    public static void onPause() {
        if (webView == null || !visible) {
            return;
        }
        webView.evaluateJavascript(
                "(function(){var b=document.getElementById('powerBtn');"
                        + "if(b&&b.textContent.trim()==='Stop')b.click();"
                        + "window.dispatchEvent(new Event('pagehide'));})();",
                null);
        webView.onPause();
    }

    public static void onResume() {
        if (webView != null && visible) {
            webView.onResume();
        }
    }

    public static void destroy() {
        if (webView != null) {
            if (windowManager != null) {
                try {
                    windowManager.removeViewImmediate(webView);
                } catch (RuntimeException ignored) {
                    // Already removed.
                }
            }
            webView.stopLoading();
            webView.destroy();
            webView = null;
        }
        visible = false;
        windowManager = null;
        layout = null;
        webRoot = null;
        activity = null;
        pendingPermission = null;
    }

    /** Called by the activity once Android has the user's answer. */
    public static void onPermissionResult(int requestCode, int[] grantResults) {
        if (requestCode != REQUEST_CODE) {
            return;
        }
        PermissionRequest request = pendingPermission;
        pendingPermission = null;
        if (request == null) {
            return;
        }
        boolean granted = grantResults.length > 0
                && grantResults[0] == PackageManager.PERMISSION_GRANTED;
        if (granted) {
            grant(request);
        } else {
            deny(request);
        }
    }

    private static WebView create(Activity host) {
        WebView view = new WebView(host);
        view.setBackgroundColor(Color.parseColor(BACKGROUND));
        view.setOverScrollMode(View.OVER_SCROLL_NEVER);
        view.setVerticalScrollBarEnabled(false);
        view.setHorizontalScrollBarEnabled(false);
        view.setLongClickable(false);

        WebSettings settings = view.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setMediaPlaybackRequiresUserGesture(false);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setSupportZoom(false);
        settings.setBuiltInZoomControls(false);
        settings.setDisplayZoomControls(false);

        view.setWebViewClient(new WebViewClient() {
            @Override
            public WebResourceResponse shouldInterceptRequest(
                    WebView v, WebResourceRequest request) {
                Uri uri = request.getUrl();
                if (!isLocal(uri)) {
                    return null;
                }
                return serve(uri);
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest request) {
                return !isLocal(request.getUrl());
            }
        });

        view.setWebChromeClient(new WebChromeClient() {
            @Override
            public void onPermissionRequest(PermissionRequest request) {
                Activity current = activity;
                if (current == null || !wantsAudio(request.getResources())) {
                    deny(request);
                    return;
                }
                if (AudioRecorder.hasPermission(current)) {
                    grant(request);
                    return;
                }
                if (pendingPermission != null) {
                    deny(pendingPermission);
                }
                pendingPermission = request;
                current.requestPermissions(
                        new String[] {Manifest.permission.RECORD_AUDIO}, REQUEST_CODE);
            }
        });
        return view;
    }

    private static boolean isLocal(Uri uri) {
        return uri != null
                && "https".equals(uri.getScheme())
                && "appassets.androidplatform.net".equals(uri.getHost());
    }

    private static boolean wantsAudio(String[] resources) {
        if (resources == null) {
            return false;
        }
        for (String resource : resources) {
            if (PermissionRequest.RESOURCE_AUDIO_CAPTURE.equals(resource)) {
                return true;
            }
        }
        return false;
    }

    private static void grant(PermissionRequest request) {
        try {
            request.grant(new String[] {PermissionRequest.RESOURCE_AUDIO_CAPTURE});
        } catch (RuntimeException ignored) {
            // The page closed or withdrew the request before the answer arrived.
        }
    }

    private static void deny(PermissionRequest request) {
        try {
            request.deny();
        } catch (RuntimeException ignored) {
            // The request is already gone.
        }
    }

    /** Answer a request from the app's own files instead of the network. */
    private static WebResourceResponse serve(Uri uri) {
        String root = webRoot;
        if (root == null) {
            return notFound();
        }
        String path = uri.getPath();
        if (path == null || path.isEmpty() || "/".equals(path)) {
            path = "/index.html";
        }
        // Service workers are not needed: every file is already inside the APK.
        // Registering one would try to cache over the network, so refuse it.
        if ("/sw.js".equals(path)) {
            return notFound();
        }
        try {
            File dir = new File(root).getCanonicalFile();
            File file = new File(dir, path.substring(1)).getCanonicalFile();
            if (!file.getPath().startsWith(dir.getPath() + File.separator)
                    || !file.isFile()) {
                return notFound();
            }
            String mime = mimeOf(file.getName());
            String encoding = isText(mime) ? "utf-8" : null;
            Map<String, String> headers = new HashMap<>();
            headers.put("Cache-Control", "no-store");
            headers.put("X-Content-Type-Options", "nosniff");
            return new WebResourceResponse(
                    mime, encoding, 200, "OK", headers, new FileInputStream(file));
        } catch (IOException error) {
            return notFound();
        }
    }

    private static String mimeOf(String name) {
        String lower = name.toLowerCase(Locale.ROOT);
        int dot = lower.lastIndexOf('.');
        String extension = dot == -1 ? "" : lower.substring(dot + 1);
        switch (extension) {
            case "html":
                return "text/html";
            case "js":
            case "mjs":
                return "application/javascript";
            case "css":
                return "text/css";
            case "json":
                return "application/json";
            case "svg":
                return "image/svg+xml";
            case "ico":
                return "image/x-icon";
            case "png":
                return "image/png";
            case "webmanifest":
                return "application/manifest+json";
            case "txt":
                return "text/plain";
            default:
                return "application/octet-stream";
        }
    }

    private static boolean isText(String mime) {
        return mime.startsWith("text/")
                || mime.startsWith("application/javascript")
                || mime.startsWith("application/json")
                || mime.startsWith("application/manifest");
    }

    private static WebResourceResponse notFound() {
        Map<String, String> headers = new HashMap<>();
        headers.put("Cache-Control", "no-store");
        byte[] body = "Not found\n".getBytes();
        return new WebResourceResponse(
                "text/plain",
                "utf-8",
                404,
                "Not Found",
                headers,
                new ByteArrayInputStream(body));
    }
}
