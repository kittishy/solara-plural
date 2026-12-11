# Solara QA2 — homologation Android APK (Rust embedded)

Debug-signed, sideload-only APK that shells the **QA2 Rust deployment**
(`https://solara-rust-db-qa2.vercel.app`) in a WebView, with the navigation
policy and health string implemented in a Rust native library
(`libsolara_native.so`) compiled into the APK. Built for homologation of
the Rust web app on Android; it is **not** the production app.

## Identity

| Field | Value | Why |
|---|---|---|
| applicationId | `com.solara.plural.qa2` | Derived from the production id `com.solara.plural` but distinct, so this debug-signed APK installs side-by-side with the signed production APK (same id + different signer would be rejected). |
| versionName/code | `0.1.0-qa2` / `1` | Homologation lineage, independent of production `1.0.4`. |
| Signature | Gradle debug key | No keystore, no public signature, no store submission. |
| Target host | `solara-rust-db-qa2.vercel.app` | QA2 deployment of the Rust app (branch `solara/rust-web`). Never production. |

## Reference implementation

Ported from the real production project at `solara-plural-apk`
(Capacitor 8, `android/`, `capacitor.config.json`, `build-apk.ps1` — read
only; the existing release APK/AAB files there were not touched, and no
release keystore or `google-services.json` was read or copied), plus the
historical Expo shell in commit `3841355` (`mobile-app/`), which only
informed the navigation/screen inventory. The TWA/Bubblewrap artifacts in
the web repo's `build/twa` are a different distribution path and were not
used as implementation evidence.

| Production Capacitor shell | This homologation shell |
|---|---|
| `BridgeActivity` loading `https://solara-plural.vercel.app` | Framework `Activity` + WebView loading the QA2 host |
| WebView tuning in `MainActivity.java` (hardware layer, DOM storage, autosizing, overscroll, scrollbar rules, no zoom controls, media without gesture, cookies on) | Ported 1:1 |
| `solara:native-resume` event dispatched on `onResume` | Ported 1:1 (web `ServiceWorkerRuntime` depends on it) |
| `POST_NOTIFICATIONS` requested at startup (code 1001) | Ported 1:1 (manifest + runtime request) |
| Capacitor PushNotifications (FCM token → `/api/notifications/native-tokens`) | **Not available** — see Push below |
| Capacitor file chooser / downloads | Native `onShowFileChooser` + `DownloadManager` (session cookie forwarded as a header, never logged) |
| Deep links via Capacitor `server.hostname` | `VIEW`/`BROWSABLE` intent-filter for the QA2 host, routed through the Rust navigation policy; back button walks WebView history |
| Splash screen plugin | Window background `#0e0b16` (PWA theme color); no splash plugin |

Deliberate hardening deviations from the reference shell: mixed content
`NEVER_ALLOW` (reference allows compatibility mode), third-party cookies
off, `allowBackup=false` (reference: true), `usesCleartextTraffic=false`,
WebView debugging explicitly off, SSL errors always cancel. The QA2
session cookie is a first-party `__Host-` cookie, so none of this breaks
login.

## Push notifications — honest limitation

The production app registers an FCM token through
`window.Capacitor.Plugins.PushNotifications` (see
`lib/notifications/native-push.ts` in the web repo). This shell does not
fake a Capacitor global: the web SSE gate disables the in-app realtime
stream when `isCapacitorNative()` is true, so pretending to be Capacitor
without a real FCM token would silently break foreground notifications.
Instead the web app sees a plain browser/WebView context, keeps the SSE
stream, and reports native push as unavailable. The
`POST_NOTIFICATIONS` permission flow is preserved, but no token is
registered. Wiring real FCM later requires the project's own
`google-services.json` and Firebase dependencies — intentionally out of
scope for this homologation build.

## Rust native module (`android/native`)

Standalone crate (not a workspace member; zero dependencies, std-only
hand-written JNI surface — function-table indexes verified against the
NDK `jni.h`):

- `solara_native_health` / `Java_..._NativeBridge_nativeHealth` — build
  health string shown in the shell status line and exposed read-only to
  page JS as `window.SolaraNative.health()`.
- `solara_native_decide_navigation` / `Java_..._nativeDecideNavigation` —
  navigation policy: QA2 https → internal WebView; other https and
  tel/mailto/sms/intent/market → external app; http, file, data,
  javascript and anything malformed → blocked.
- Host unit tests (`cargo test`) pin the policy, including lookalike-host
  rejection.

Gradle tasks `buildRustNative_*` compile the crate for
`aarch64-linux-android` (arm64-v8a) and `x86_64-linux-android`
(x86_64 emulator) with the NDK clang linker, and `copyRustNative` stages
the `.so` files into `src/main/jniLibs` before `preBuild`. If the library
fails to load on a device, `NativeBridge` falls back to a minimal Java
mirror of the same policy and the status line says so.

No database, credentials or secrets are stored on the device by this
shell. The only persisted state is the WebView profile (cookies/DOM
storage for the QA2 session), excluded from Android backup.

## Build

Prerequisites (already present on the reference machine): JDK 17,
Android SDK + NDK under `%LOCALAPPDATA%\Android\Sdk`, Rust stable with
`rustup target add aarch64-linux-android x86_64-linux-android`.

```powershell
cd android
.\build-apk.ps1            # rust targets + cargo test + assembleDebug + verify
# or manually:
.\gradlew.bat assembleDebug
```

Output: `android/app/build/outputs/apk/debug/app-debug.apk`, copied to
`android/Solara-QA2-homolog.apk` (gitignored). Verify with
`apksigner verify --print-certs`, `aapt dump badging` and
`aapt list <apk> | findstr ^lib/`.

## Limitations

- WebView shell, not a native UI rewrite: visual/behavior parity with a
  hypothetical full-native app is **not** claimed. The QA2 web app is the
  UI; the shell preserves navigation, session, uploads, downloads and
  deep links.
- No FCM push token registration (see above); foreground realtime works
  over the page's SSE stream.
- Downloads on API 24–28 fall back to the external browser (shared
  Downloads would need a storage permission this shell does not request).
- Debug signature: Android will not update the production app with this
  APK (different package id and signer), which is intentional.
