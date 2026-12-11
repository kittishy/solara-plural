package com.solara.plural.qa2;

import android.net.Uri;
import android.webkit.JavascriptInterface;

/**
 * Bridge to the Rust native library embedded in this APK
 * ({@code libsolara_native.so}, built from {@code android/native}).
 *
 * The navigation policy and the health string live in Rust
 * ({@code solara_native_decide_navigation} / {@code solara_native_health}).
 * If the library cannot be loaded for the current ABI, the shell falls back
 * to the equivalent minimal Java policy so the app stays usable; the status
 * line then reports the library as unavailable instead of pretending.
 */
public final class NativeBridge {

    public static final int ROUTE_INTERNAL = 0;
    public static final int ROUTE_EXTERNAL = 1;
    public static final int ROUTE_BLOCK = 2;

    private static final boolean LIBRARY_LOADED;

    static {
        boolean loaded;
        try {
            System.loadLibrary("solara_native");
            loaded = true;
        } catch (Throwable t) {
            loaded = false;
        }
        LIBRARY_LOADED = loaded;
    }

    private NativeBridge() {
    }

    private static native String nativeHealth();

    private static native int nativeDecideNavigation(String url, String allowedHost);

    public static boolean isAvailable() {
        return LIBRARY_LOADED;
    }

    public static String health() {
        if (LIBRARY_LOADED) {
            try {
                String health = nativeHealth();
                if (health != null && !health.isEmpty()) {
                    return health;
                }
            } catch (Throwable ignored) {
                // Fall through to the explicit unavailable marker below.
            }
        }
        return "solara-rust-native/unavailable (Java fallback)";
    }

    public static int decideNavigation(String url, String allowedHost) {
        if (LIBRARY_LOADED) {
            try {
                return nativeDecideNavigation(url, allowedHost);
            } catch (Throwable ignored) {
                // Fall through to the Java policy.
            }
        }
        return decideNavigationJavaFallback(url, allowedHost);
    }

    /** Minimal mirror of the Rust policy, used only when the .so is missing. */
    private static int decideNavigationJavaFallback(String url, String allowedHost) {
        if (url == null || url.trim().isEmpty()) {
            return ROUTE_BLOCK;
        }
        Uri uri;
        try {
            uri = Uri.parse(url.trim());
        } catch (RuntimeException e) {
            return ROUTE_BLOCK;
        }
        String scheme = uri.getScheme();
        if (scheme == null) {
            return ROUTE_BLOCK;
        }
        if ("https".equalsIgnoreCase(scheme)) {
            String host = uri.getHost();
            if (host != null && allowedHost != null && host.equalsIgnoreCase(allowedHost)) {
                return ROUTE_INTERNAL;
            }
            return host != null ? ROUTE_EXTERNAL : ROUTE_BLOCK;
        }
        if ("http".equalsIgnoreCase(scheme)) {
            return ROUTE_BLOCK;
        }
        if ("tel".equalsIgnoreCase(scheme)
                || "mailto".equalsIgnoreCase(scheme)
                || "sms".equalsIgnoreCase(scheme)
                || "intent".equalsIgnoreCase(scheme)
                || "market".equalsIgnoreCase(scheme)) {
            return ROUTE_EXTERNAL;
        }
        return ROUTE_BLOCK;
    }

    /**
     * Read-only page-JS surface ({@code window.SolaraNative.health()}).
     * Exposes nothing but the Rust health string: no tokens, no navigation
     * control, no file access.
     */
    public static final class JsInterface {
        @JavascriptInterface
        public String health() {
            return NativeBridge.health();
        }
    }
}
