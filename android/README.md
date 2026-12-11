# Solara QA2 — homologation Android builds (Rust)

Two debug-signed, sideload-only flavors of the **QA2 Rust deployment**
(`https://solara-rust-db-qa2.vercel.app`), built from this one Gradle
module. Neither is the production app.

| Flavor | applicationId | Shell | APK (gitignored) |
|---|---|---|---|
| `webview` | `com.solara.plural.qa2` | WebView loading the QA2 web app; Rust JNI navigation policy + health string | `Solara-QA2-homolog.apk` (preserved; do not overwrite) |
| `rustui` | `com.solara.plural.qa2.rust` | **Native UI rendered by Rust**: Rust builds every view via JNI and owns login/members/front/notes screens, QA2 API calls and the secure session | `Solara-QA2-RustUI.apk` |

Both ids derive from the production id `com.solara.plural` but are
distinct, so the debug-signed homologation APKs install side-by-side with
each other and with the signed production APK (same id + different signer
would be rejected). Signature is Gradle's auto-generated debug key: no
keystore, no public signature, no store submission.

## Reference implementation

Ported from the real production project at `solara-plural-apk`
(Capacitor 8, `android/`, `capacitor.config.json`, `build-apk.ps1` — read
only; its release APK/AAB files were never touched, and no release
keystore or `google-services.json` was read or copied), plus the
historical Expo shell in commit `3841355`, which only informed the
screen inventory. The TWA/Bubblewrap artifacts in the web repo are a
different distribution path and were not used as implementation evidence.

Reference behaviors preserved in both flavors: WebView tuning from
`MainActivity.java` (hardware layer, DOM storage, autosizing, overscroll,
no zoom controls, cookies on), `solara:native-resume` event (webview),
`POST_NOTIFICATIONS` requested at startup (code 1001), QA2 deep links
(webview), file chooser and authenticated downloads (webview).

Deliberate hardening deviations: mixed content `NEVER_ALLOW`,
third-party cookies off (webview), `allowBackup=false` plus
`dataExtractionRules` excluding every domain from cloud backup and
device-to-device transfer, `usesCleartextTraffic=false`, WebView
debugging off, SSL errors always cancel. The QA2 session cookie is a
first-party `__Host-` cookie, so login is unaffected.

## Push notifications — honest limitation (both flavors)

Production registers an FCM token through
`window.Capacitor.Plugins.PushNotifications`. Neither homologation shell
fakes a Capacitor global (that would disable the web SSE gate and break
foreground realtime) and neither registers a token: no
`google-services.json` was read or copied, by instruction. The webview
flavor keeps SSE; the rustui flavor has no push at all yet. The
`POST_NOTIFICATIONS` permission flow is preserved in the manifest/startup
request. Real FCM later requires the project's own Firebase config.

## Rust native module (`android/native`)

Standalone crate (not a member of the `rust/` server workspace), built
for `aarch64-linux-android` and `x86_64-linux-android` by Gradle tasks
`buildRustNative_*` (NDK clang as linker/CC/CXX/AR) staged into
`src/main/jniLibs` before `preBuild`.

- **Std-only JNI surface** (`jni.rs`): hand-written function-table calls;
  indexes verified against the NDK `jni.h`. Java bridges are intentionally
  tiny: host Activity, `RustClickListener`, `runOffMain`/`postToUi`
  threading, and `SecureStore`.
- **WebView policy** (`lib.rs`): same-host https internal, other https and
  tel/mailto/sms/intent/market external, http/file/data/javascript blocked;
  health string for the status line and `window.SolaraNative.health()`.
- **Rust-rendered UI** (`app.rs`, `ui.rs`): screen state machine
  (Login/Members/Front/Notes) building framework widgets via JNI. Typed
  text is preserved across rebuilds; layouts avoid LinearLayout weight
  (weighted children measured zero on device; tab bar sits above the
  `MATCH_PARENT` scroll area instead).
- **QA2 API client** (`api.rs`): ureq + rustls (`https://…qa2.vercel.app`),
  HTTPS-only with cleartext redirects refused, response bodies capped at
  2 MiB, `serde_json` parsing tolerant to camelCase/snake_case spellings.
  Login = `POST /api/auth/login` (204 + `__Host-solara_session` cookie).
  Members/notes/front writes go through the same cookie session
  (`POST/PUT/DELETE /api/members[/{id}]`, `/api/notes[/{id}]`,
  `POST /api/front` with `memberIds`/`memberTiers`/`note`);
  the pinned note id comes from `GET /api/notes/pinned` because the
  notes list payload carries no pin flag. Lists paginate for real
  (verified against the deployed QA2 API): members return
  `data: {data, total}` with stable name,id order; notes return a bare
  array (no total), so "more pages" there is inferred from a full page.
  The UI loads 25 at a time and appends pages without duplicating ids.
- **Secure session** (`session.rs` + `SecureStore.java`): the cookie pair
  is AES-256-GCM encrypted with an AndroidKeystore key; only ciphertext
  lands in private SharedPreferences. Restored on launch, cleared on
  logout or 401. No credentials are stored anywhere. API failures are a
  typed enum (`Unauthorized`/`Forbidden`/`Network`/`Http`/`Parse`), never
  sniffed from message text: only 401 tears the session down (in-memory
  state, typed form globals including the password field, encrypted
  session and snapshot — one shared cleanup used by logout and every
  401). A 403 is an authorization refusal, not an invalid session: the
  error is shown, the session and cache are kept, and the UI does not
  fall into offline mode. Each dispatched task captures the session
  generation + cookie; a generation counter bumped on login, logout,
  restore and every 401 makes late results from a previous session
  discard themselves instead of overwriting the current one (or writing
  its snapshot under the new session's fingerprint).
- **Offline snapshot cache** (`app.rs` `Snapshot` + `SecureStore.saveCache`):
  after every successful online load/write, members + current front +
  notes (+ pin and pagination cursors) are serialized to JSON and stored
  AES-GCM-encrypted in separate prefs under a separate keystore alias,
  bound to the session by a cookie fingerprint (FNV-1a hash, no credential
  material). With no network at restore, the snapshot is shown with a
  visible "Modo offline · dados de …" banner instead of dropping the
  session; failed tab loads stay on screen with in-memory data. Logout,
  any 401, and login (new account) all clear the cache with the session.

## Build

Prerequisites (present on the reference machine): JDK 17, Android SDK +
NDK under `%LOCALAPPDATA%\Android\Sdk`, Rust stable with
`rustup target add aarch64-linux-android x86_64-linux-android`. On this
machine the host-target build scripts of TLS dependencies also need
`dlltool` (MSYS2 mingw64 bin on PATH; `build-apk.ps1` adds it when found
and uses `--no-daemon`).

```powershell
cd android
.\build-apk.ps1 -Flavor rustui     # default: Rust UI shell
.\build-apk.ps1 -Flavor webview    # WebView shell -> Solara-QA2-homolog.apk
# or manually:
.\gradlew.bat assembleRustuiDebug --no-daemon
```

Outputs land in `app/build/outputs/apk/<flavor>/debug/` and are copied to
the flavor's `Solara-QA2-*.apk` name above (gitignored). Verify with
`apksigner verify --print-certs`, `aapt dump badging`,
`aapt list <apk> | findstr ^lib/`, and `llvm-nm -D` on the `.so` files.

## Validated (rustui, emulator AVD solara-qa-35, API 35 x86_64)

Synthetic QA2 account + 2 members + 1 note seeded via the API, then the
full journey driven over adb/uiautomator: Rust-rendered login → member
list from the API → Front tab → set front → Notes tab → create note from
the UI → force-stop + relaunch → session restored from secure store with
members visible. No crash in logcat for the package.

Extended build (2026-12-11) revalidated end-to-end on the same AVD with a
fresh synthetic QA2 account, every write confirmed against the QA2 API:
member created/edited (name + tags)/deleted with two-tap confirmation
from the Rust UI, local member search over the loaded list, note
created/edited/pinned/deleted from the UI, and a front defined with note
text and a non-primary tier (`cofront`). Force-stop + relaunch restored
the encrypted session with the edited member visible.

Offline/pagination build (2026-12-11) revalidated on the same AVD:
27 members / 27 notes seeded via the API → UI loads page 1 (25) with
server total, "Carregar mais" appends the rest with no duplicates and
the button disappears at the end (both lists) → radios off, force-stop,
relaunch shows the encrypted snapshot with the offline banner and
capture timestamp; offline tab switches and refresh keep the cached
lists on screen → radios on, refresh returns online and the banner
clears → logout, radios off, relaunch shows only the login screen
(session and cache both gone). Colored avatar initials render for every
member, including one carrying an https `avatarUrl` + custom `color`.

Small-screen layout fix (2026-12-11) validated at 320×640dp (@160dpi)
on the same AVD: the tab bar and every horizontal action row (front
tier toggle, note edit/pin/delete, member edit/delete) now sit inside
a `HorizontalScrollView`, so buttons that used to overflow the viewport
(Sair off-screen, Notas truncated, Tier and Excluir clipped) are all
reachable by horizontal scrolling; tapping Tier after scrolling cycles
it, and logout from the scrolled tab bar works. Normal-size regression
(login → lists → tabs → logout → login) stayed clean, no FATAL in
logcat. Note the scroll position resets on every re-render (the whole
tree is rebuilt), so a row may need one horizontal scroll per screen
visit at 320dp.

## Limitations / what is missing

- `rustui` covers the core journeys but is not feature parity: avatars
  are colored initials only (member `color` when set, otherwise a hashed
  palette) — rendering an https avatar *image* needs an async bitmap
  bridge (worker fetch → Bitmap global → ImageView), which is not
  zero-cost in this JNI UI, so it is deliberately not done yet; member
  editing covers name/tags/pronouns/role and resends stored
  color/avatar (no color/description/custom-field editing); note editing
  covers content and pin only (title/category/member link are resent as
  stored, never edited here); search is a client-side filter over the
  loaded pages; pagination loads 25 at a time and the snapshot mirrors
  the latest online state (first page after a fresh online restore until
  pages are loaded again); delete-note has no confirmation step
  (member delete does).
- Offset pagination can skip (or re-see) an item when another client
  mutates the list before the cursor between page loads — members order
  by name, notes by updated_at, so an edit/insert/delete mid-pagination
  shifts the window. Self-heals with Atualizar (refresh reloads the
  first page); appends are deduped by id so nothing duplicates.
- No push registration in either flavor (see above); no TWA/assetlinks
  (deliberate: these are homologation shells, not the production TWA).
- Webview downloads on API 24–28 fall back to the external browser.
- arm64-v8a is compile/symbol-verified but was executed only on the
  x86_64 emulator; a real arm64 device run is still pending.
- Debug signature only; Android will not update the production app with
  either APK (different package ids and signer), which is intentional.
