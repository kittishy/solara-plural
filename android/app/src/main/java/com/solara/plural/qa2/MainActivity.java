package com.solara.plural.qa2;

import android.Manifest;
import android.app.Activity;
import android.app.DownloadManager;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.view.View;
import android.webkit.CookieManager;
import android.webkit.DownloadListener;
import android.webkit.SslErrorHandler;
import android.webkit.URLUtil;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * QA2 homologation shell.
 *
 * Ported from the production Capacitor shell (solara-plural-apk,
 * {@code com.solara.plural.MainActivity}): same WebView tuning, notification
 * permission request at startup and the {@code solara:native-resume} event
 * the web app listens for. Differences are deliberate and documented in
 * android/README.md: QA2 host instead of production, package id
 * {@code com.solara.plural.qa2} (side-by-side with the signed production
 * APK), framework Activity instead of BridgeActivity, mixed content and
 * third-party cookies off, no backup of the WebView profile/session.
 *
 * Navigation decisions are delegated to the Rust native library
 * ({@link NativeBridge}); the same-host WebView session (cookies included)
 * is never intercepted, logged or copied anywhere.
 */
public class MainActivity extends Activity {

    static final String QA2_HOST = "solara-rust-db-qa2.vercel.app";
    private static final String QA2_URL = "https://" + QA2_HOST + "/";
    private static final int NOTIFICATION_PERMISSION_REQUEST_CODE = 1001;
    private static final int FILE_CHOOSER_REQUEST_CODE = 1002;
    private static final String WEBVIEW_STATE_KEY = "solara-webview-state";

    private WebView webView;
    private ValueCallback<Uri[]> fileChooserCallback;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        requestNotificationPermissionIfNeeded();

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(0xFF0E0B16);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.LOLLIPOP) {
            getWindow().setStatusBarColor(0xFF0E0B16);
        }

        TextView status = new TextView(this);
        status.setText("Solara QA2 (homologação) · " + NativeBridge.health());
        status.setTextColor(0xFFCFC6E8);
        status.setTextSize(11f);
        status.setTypeface(android.graphics.Typeface.MONOSPACE);
        status.setPadding(24, 14, 24, 14);
        root.addView(status, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT));

        webView = new WebView(this);
        webView.setLayoutParams(new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));
        root.addView(webView);
        setContentView(root);

        configureWebView();

        if (savedInstanceState != null) {
            Bundle webViewState = savedInstanceState.getBundle(WEBVIEW_STATE_KEY);
            if (webViewState != null) {
                webView.restoreState(webViewState);
                return;
            }
        }
        webView.loadUrl(startUrlFromIntent(getIntent()));
    }

    private void configureWebView() {
        // Performance: enable hardware acceleration (reference shell parity).
        webView.setLayerType(View.LAYER_TYPE_HARDWARE, null);
        webView.clearCache(false);

        // Enable vertical scrolling with overscroll.
        webView.setOverScrollMode(WebView.OVER_SCROLL_ALWAYS);
        webView.setNestedScrollingEnabled(true);
        webView.setVerticalScrollBarEnabled(true);
        webView.setHorizontalScrollBarEnabled(false);

        WebSettings settings = webView.getSettings();
        settings.setDomStorageEnabled(true);
        settings.setDatabaseEnabled(true);
        settings.setCacheMode(WebSettings.LOAD_DEFAULT);
        settings.setLayoutAlgorithm(WebSettings.LayoutAlgorithm.TEXT_AUTOSIZING);
        settings.setLoadWithOverviewMode(true);
        settings.setUseWideViewPort(true);
        settings.setBuiltInZoomControls(false);
        settings.setDisplayZoomControls(false);
        settings.setJavaScriptEnabled(true);
        settings.setMediaPlaybackRequiresUserGesture(false);
        // Deliberately stricter than the reference shell (which allows mixed
        // content): QA2 is https-only, cleartext is refused end to end.
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        webView.setWebContentsDebuggingEnabled(false);

        CookieManager cookieManager = CookieManager.getInstance();
        cookieManager.setAcceptCookie(true);
        // First-party QA2 session cookie works without third-party cookies;
        // keep them off (the reference shell enables them for Capacitor).
        cookieManager.setAcceptThirdPartyCookies(webView, false);

        // Read-only Rust health string for page JS; no other native surface.
        webView.addJavascriptInterface(new NativeBridge.JsInterface(), "SolaraNative");

        webView.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                return handleNavigation(request.getUrl().toString());
            }

            @Override
            public void onReceivedSslError(WebView view, SslErrorHandler handler, android.net.http.SslError error) {
                // Never proceed past a certificate error: the QA2 session
                // cookie must not be sent over an unverifiable connection.
                handler.cancel();
            }
        });

        webView.setWebChromeClient(new WebChromeClient() {
            @Override
            public boolean onShowFileChooser(WebView view,
                                             ValueCallback<Uri[]> filePathCallback,
                                             FileChooserParams fileChooserParams) {
                if (fileChooserCallback != null) {
                    fileChooserCallback.onReceiveValue(null);
                }
                fileChooserCallback = filePathCallback;

                Intent intent = fileChooserParams.createIntent();
                String[] acceptTypes = fileChooserParams.getAcceptTypes();
                if (acceptTypes != null && acceptTypes.length > 0 && acceptTypes[0] != null) {
                    intent.putExtra(Intent.EXTRA_MIME_TYPES, acceptTypes);
                    intent.setType(acceptTypes[0]);
                } else {
                    intent.setType("*/*");
                }
                intent.setAction(Intent.ACTION_GET_CONTENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                try {
                    startActivityForResult(
                            Intent.createChooser(intent, "Selecionar arquivo"),
                            FILE_CHOOSER_REQUEST_CODE);
                    return true;
                } catch (RuntimeException e) {
                    fileChooserCallback = null;
                    return false;
                }
            }
        });

        webView.setDownloadListener(new DownloadListener() {
            @Override
            public void onDownloadStart(String url, String userAgent,
                                        String contentDisposition, String mimeType,
                                        long contentLength) {
                handleDownload(url, contentDisposition, mimeType);
            }
        });
    }

    /** Returns true when the WebView must not perform the navigation itself. */
    private boolean handleNavigation(String url) {
        int route = NativeBridge.decideNavigation(url, QA2_HOST);
        if (route == NativeBridge.ROUTE_INTERNAL) {
            return false;
        }
        if (route == NativeBridge.ROUTE_EXTERNAL) {
            openExternally(url);
        }
        return true;
    }

    private void openExternally(String url) {
        try {
            Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            startActivity(intent);
        } catch (RuntimeException ignored) {
            // No handler installed: swallow, stay in the app.
        }
    }

    private void handleDownload(String url, String contentDisposition, String mimeType) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            // Pre-29 shared Downloads needs a storage permission this
            // homologation shell deliberately does not request.
            openExternally(url);
            return;
        }
        String fileName = URLUtil.guessFileName(url, contentDisposition, mimeType)
                .replaceAll("[/\\\\]+", "_");
        DownloadManager.Request request = new DownloadManager.Request(Uri.parse(url));
        request.setMimeType(mimeType);
        request.setTitle(fileName);
        request.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, fileName);
        request.setNotificationVisibility(
                DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED);
        String cookies = CookieManager.getInstance().getCookie(url);
        if (cookies != null && !cookies.isEmpty()) {
            // Authenticated QA2 exports need the session cookie; header only,
            // never logged or persisted by this shell.
            request.addRequestHeader("Cookie", cookies);
        }
        DownloadManager manager = (DownloadManager) getSystemService(Context.DOWNLOAD_SERVICE);
        if (manager != null) {
            manager.enqueue(request);
        }
    }

    private String startUrlFromIntent(Intent intent) {
        if (intent != null && intent.getData() != null) {
            String data = intent.getData().toString();
            if (NativeBridge.decideNavigation(data, QA2_HOST) == NativeBridge.ROUTE_INTERNAL) {
                return data;
            }
        }
        return QA2_URL;
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        if (intent != null && intent.getData() != null && webView != null) {
            String data = intent.getData().toString();
            if (NativeBridge.decideNavigation(data, QA2_HOST) == NativeBridge.ROUTE_INTERNAL) {
                webView.loadUrl(data);
            }
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != FILE_CHOOSER_REQUEST_CODE || fileChooserCallback == null) {
            return;
        }
        Uri[] results = WebChromeClient.FileChooserParams.parseResult(resultCode, data);
        fileChooserCallback.onReceiveValue(results);
        fileChooserCallback = null;
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (webView == null) {
            return;
        }
        // Reference-shell parity: the web app refreshes on native resume
        // (ServiceWorkerRuntime listens for this exact event).
        webView.post(() -> webView.evaluateJavascript(
                "window.dispatchEvent(new Event('solara:native-resume'))",
                null
        ));
    }

    @Override
    public void onBackPressed() {
        if (webView != null && webView.canGoBack()) {
            webView.goBack();
            return;
        }
        super.onBackPressed();
    }

    @Override
    protected void onSaveInstanceState(Bundle outState) {
        super.onSaveInstanceState(outState);
        if (webView != null) {
            Bundle state = new Bundle();
            webView.saveState(state);
            outState.putBundle(WEBVIEW_STATE_KEY, state);
        }
    }

    private void requestNotificationPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            return;
        }
        if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                == PackageManager.PERMISSION_GRANTED) {
            return;
        }
        // Reference-shell parity (requested at startup, code 1001). The
        // homologation shell registers no FCM token — see android/README.md —
        // but the permission flow itself is preserved for both OS state
        // fidelity and a future push bridge.
        requestPermissions(
                new String[]{Manifest.permission.POST_NOTIFICATIONS},
                NOTIFICATION_PERMISSION_REQUEST_CODE
        );
    }
}
