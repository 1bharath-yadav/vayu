# Rune-Primary Android Migration & Thin Kotlin OS Bridge (design record)

*   **Author:** 1bharath-yadav
*   **Status:** Implemented; this file is retained as historical design rationale, not a live migration checklist.
*   **Date:** 2026-12-27

--------------------------------------------------------------------------------

> **Current state:** The Android APK now uses the shared Rune UI from `ui/` with Kotlin services for Android framework integration. The implementation is in `mobile/`; build it with `bash mobile/build.sh --mode rune --abi arm64-v8a`. The phases and blockers below describe the original proposal and are not outstanding work items.

## Overview

At the time this proposal was written, Vayu maintained two separate UI codebases for the same product: **11,597 lines of cross-platform Rust/Rune** in `ui/` and **16,009 lines of hand-written Kotlin UI, state, and RPC clients** in `mobile/src/dev/vayu/bubble/`. The migration described here has since been implemented.

Our pinned Rune checkout (`anomalyco/rune` rev `fe9b5cf`) ships a native Android host (`crates/rune/android/` + `crates/rune/src/platform/android/`) that renders Rune's GPU UI onto an Android `SurfaceView` via `ANativeWindow` and JNI. `cargo check --manifest-path ui/Cargo.toml --target aarch64-linux-android --offline` already passes with zero errors once `desktop-shell`, `dbus`, and `x11` are gated out.

This design migrates Vayu's Android app to **one Rune UI codebase (`ui/` compiled as `cdylib`)** plus a **thin, stateless Kotlin OS driver layer** covering only the Android framework entry points that JVM/ART requires.

## The Problem

1.  **Two divergent UI implementations:** Bugs fixed in one codebase recur in the other (e.g., Android's Swarm canvas mixing saved chat sessions while Rune showed only workers; Rune missing `project_capacity` and `+ Add dispatch rule` while Android had them).
2.  **16,009 lines of redundant Kotlin:** Screens, navigation, JSON parsing, state management, Markdown/OpenUI renderers, and TCP RPC clients are duplicated in Kotlin even though Rune's Android host already provides rendering, IME text input, selection handles, clipboard, photo picker, share sheet, TalkBack, haptics, SAF document picking, and deep links.
3.  **Migration blockers recorded at proposal time (historical):**
    *   **Free disk is critically low (`5.2 GB` free / 98% full on `/home`).** Installing the Android NDK (~2–3 GB unpacked) plus Rust `aarch64-linux-android` build artifacts (~1.5–2.5 GB) risks exhausting disk mid-build unless caches are cleaned first or an alternate build location is used.
    *   **Missing Android native toolchain:** No `ndk/` directory under `~/.local/share/android-sdk`, no `cargo-ndk`, and no `rune` CLI on `PATH` (only `aarch64-linux-android` `rust-std` is installed).
    *   **Desktop-only runtime assumptions in `ui/`:** `models.rs` reads `HOME`/`XDG_CONFIG_HOME`, `rpc.rs` and `hud_ipc.rs` assume `XDG_RUNTIME_DIR/vayu.sock`, `rpc.rs` calls Linux desktop file pickers/openers, and `main.rs` calls `rune::run_windows` instead of `rune::android_main!`.
    *   **Platform views:** Rune renders inside its own `SurfaceView` and cannot embed Android's `WebView` inline for HTML artifacts.

## Goals

*   **Single UI source of truth:** Run `ui/` on Linux, Windows, and Android from one codebase (`cdylib` via `rune::android_main!` on Android, `[[bin]]` on desktop).
*   **Eliminate redundant Kotlin:** Remove roughly **12,000+ lines** of duplicate Kotlin UI, state, icon, Markdown/OpenUI, and RPC files **only after** the Rune APK builds, installs, and passes end-to-end smoke checks.
*   **Keep Kotlin strictly stateless:** Retain only mandatory Android OS entry points (`BubbleService`/`BubbleVoice`, `VayuAccessibilityService`, `TermuxBridge`/`TermuxProbeReceiver`, `SelfAdbPairManager`/`AdbPairReceiver`, `VoiceEngine`/`AudioLoopbackBridge`, `ShareController`/`VayuFileProvider`, and standalone `WebViewActivity` for HTML artifacts) behind one narrow JNI bridge (`VayuAndroidBridge.kt`).
*   **Safe build & disk budget:** Document and enforce a pre-build disk check/cleanup step so the migration never fills `/home` (target `>= 8 GB` free before NDK install and `cargo` Android linking).
*   **Preserve existing APK rollback:** Keep the current working `mobile/build/vayu-bubble.apk` buildable on its own branch/tag or toggle until the Rune APK passes parity checks on the phone.

## Non-Goals

*   Rewriting Android's `AccessibilityService`, `ForegroundService` overlay bubble, Termux `RUN_COMMAND` IPC, wireless ADB pairing notification, or `SpeechRecognizer`/`TextToSpeech` system calls in Rust.
*   Embedding an interactive Android `WebView` inside Rune's GPU layout tree (HTML artifacts launch in a separate `WebViewActivity` or system browser).
*   Switching to Gradle (keep `mobile/build.sh` script-based packaging unless Rune's `dev.rune.*` host strictly requires Gradle).
*   Deleting any existing Kotlin file before the Rune `.so` APK builds and passes device smoke tests.

## Resolved Decisions (from Step 2 Review)

*   **Disk space:** `/home` now has **20 GB free (91% used)**. Install one NDK version only. Do **not** point `CARGO_TARGET_DIR` at `/tmp` (verified `/tmp` is a `7.7 GB` tmpfs). Keep `CARGO_TARGET_DIR` on `/home` with dependency debug info disabled.
*   **Build tool:** Stay Gradle-free using `cargo-ndk` + `mobile/build.sh` (`aapt2`/`kotlinc`/`d8`/`zipalign`/`apksigner`), with `--abi arm64-v8a` default and optional `--abi x86_64` for Waydroid smoke tests.
*   **HTML Artifacts:** Keep standalone `WebViewActivity` for custom JS SAF bridges and `127.0.0.1:7878` session tokens.
*   **Overlay Bubble:** Keep `BubbleService.kt` as native Android Views (`TYPE_APPLICATION_OVERLAY`); tapping it opens/focuses `RuneActivity`.
*   **`VayuAndroidBridge` transport:** **Option A (Scoped JNI shim)** locked in with three constraints:
    1. Isolate all `unsafe` strictly inside `ui/android_jni.rs` (replacing `#![forbid(unsafe_code)]` with `#![deny(unsafe_code)]` at crate root).
    2. Never hold raw `Activity` references in Rust — route calls through static methods on `VayuAndroidBridge.kt` backed by `applicationContext` and a `WeakReference<Activity>` for UI intents.
    3. Android release profile uses `opt-level = "z"`, `lto = "thin"`, `codegen-units = 1`, and `strip = true` (targeting `arm64-v8a` APK under ~10 MB).

## Critical User Journeys (CUJs)

### CUJ 1: Cold Launch & Live Daemon Connection (Android)

*   **Given**: Termux runs `vayu daemon start --tcp 127.0.0.1:7878 --allow-prompt` (or remote Tailscale Serve endpoint with paired bearer token) and the Rune-based `vayu-bubble.apk` is installed.
*   **When**: User opens the Vayu app icon.
*   **Then**: `RuneActivity` loads `libvayu_ui.so`, Kotlin injects `filesDir` and launches the saved TCP endpoint config, Rune renders the Chat screen respecting `cx.safe_area()` and `cx.keyboard_inset()`, connects over TCP (never attempting `vayu.sock`), and renders live Dots/Workers/Sessions.

### CUJ 2: Native Text, Markdown & OpenUI Plugin Turn

*   **Given**: User opens Chat on Android inside Rune.
*   **When**: User toggles `MD` / `OpenUI`, dictates via the Mic button (invoking Kotlin `VoiceEngine` over JNI) or types using Android IME, and sends to `firstmate`.
*   **Then**: The `1.8 s` grace cancel strip appears inside Rune; cancelling aborts before any daemon subprocess spawns. On reply, Markdown or OpenUI cards render natively via `ui/chat_render.rs` and `ui/openui_view.rs`, and OpenUI action buttons dispatch straight back into chat.

### CUJ 3: OS Hardware Action (Share, Self-ADB, Accessibility, Floating Bubble)

*   **Given**: User shares a YouTube link from Chrome via `ACTION_SEND`, taps **Enable Bubble**, or triggers wireless ADB pairing.
*   **Then**: Thin Kotlin receivers/services handle the JVM OS contract (`content://` fd or URL forwarded across `VayuAndroidBridge.kt` JNI into Rust, or `BubbleService` overlay launched while keeping `VayuAccessibilityService` `:7880` alive with zero UI state duplicated in Kotlin).

### CUJ 4: Rotation, Background & Process Survival

*   **Given**: User is mid-chat in the Rune Android app with an active prompt or bubble.
*   **When**: User rotates the phone, presses Home, or switches apps.
*   **Then**: `RuneActivity` retains the live `Runtime<S>` across configuration change (`onRetainNonConfigurationInstance`), reattaches the `SurfaceView` without losing messages or state, and releases destroyed Activity references cleanly.

--------------------------------------------------------------------------------

## Technical Plan (Architecture)

### High-Level Component Boundary

```text
+-------------------------------------------------------------------+
| Android APK (dev.vayu.bubble) — Gradle-free mobile/build.sh       |
|                                                                   |
|  +---------------------------+    +----------------------------+  |
|  | Rune Host (dev.rune.*)    |    | Thin Kotlin OS Drivers     |  |
|  | - RuneActivity (retained) |    | - BubbleService / Voice    |  |
|  | - RuneView (SurfaceView)  |    | - VayuAccessibilityService |  |
|  | - IME, Selection, Clip,   |    | - TermuxBridge / ProbeRx   |  |
|  |   PhotoPicker, Share,     |    | - SelfAdbPair / AdbPairRx  |  |
|  |   TalkBack, SAF, Links    |    | - VoiceEngine / Loopback   |  |
|  +-------------+-------------+    | - ShareRx / FileProvider   |  |
|                | ANativeWindow    | - WebViewActivity (HTML)   |  |
|                v (JNI_OnLoad)     +-------------+--------------+  |
|  +---------------------------+                  |                 |
|  | libvayu_ui.so (cdylib)    |<-----------------+                 |
|  | rune::android_main!       |  VayuAndroidBridge.kt              |
|  | - All UI screens & state  |  (stateless OS event/command bus)  |
|  | - Chat (Markdown+OpenUI)  |                                    |
|  | - Swarm, Dots, Settings   |                                    |
|  | - TCP/HTTPS RPC client    |                                    |
|  +-------------+-------------+                                    |
+----------------|--------------------------------------------------+
                 | TCP 127.0.0.1:7878 (Termux) or Tailscale HTTPS
                 | (Authorization: Bearer <paired token>)
                 v
        +------------------+
        |   vayu daemon    |
        +------------------+
```

### Verified Upstream Rune Host Compatibility (`fe9b5cf`)

Checked directly against `anomalyco/rune` at pinned rev `fe9b5cfd5409a32d66958d3ecad4645197ae2c75`:

*   **Zero `androidx.*` dependencies** in the core 7 files (`RuneActivity.kt`, `RuneView.kt`, `RuneInputConnection.kt`, `RuneSelectionOverlay.kt`, `RuneClipboard.kt`, `RunePhotoPicker.kt`, `RuneShare.kt`). They import only `android.*`, `java.*`, `kotlin.*`, and `org.json.JSONObject` (included in `android.jar`). Non-core files (`RuneMediaPlayer.kt`, `RuneHlsEngine.kt`, `RuneCredentials.kt`, `RuneDisplayFeatures.kt`) are excluded unless needed so `kotlinc` + `d8` stays completely Gradle-free with zero extra `.jar` files.
*   **`JNI_OnLoad` ownership:** `rune::android_main!` emits `JNI_OnLoad` calling `rune::__android::jni_on_load(vm, entry)`. Custom Kotlin bridges **must not** define a second `JNI_OnLoad`.
*   **Manifest contract:** `AndroidManifest.xml` declares `dev.rune.RuneActivity` with `<meta-data android:name="dev.rune.lib_name" android:value="vayu_ui" />`, `android:configChanges="orientation|screenSize|screenLayout|keyboardHidden|uiMode|density"`, and `android:windowSoftInputMode="adjustNothing"`.

### `ui/` Android Adaptation Contract

1.  **Crate Type & Entry Point (`ui/Cargo.toml`, `ui/main.rs`):**
    *   Add `[lib] name = "vayu_ui"; crate-type = ["cdylib", "rlib"]; path = "lib.rs"` alongside the desktop `[[bin]] vayu-ui` (keeping shared code in `lib.rs` with zero duplication).
    *   Gate desktop-only Rune features (`desktop-shell`, `dbus`, `x11`) under `[target.'cfg(not(target_os = "android"))'.dependencies]` (already done and verified via `cargo check --target aarch64-linux-android --offline`).
    *   Add `#[cfg(target_os = "android")] pub fn android_start()` wrapped with `rune::android_main!(android_start)`. Call `App::new(spec).run()` and pad the root layout using `cx.safe_area()` and `cx.keyboard_inset()`.
2.  **Platform Paths (`ui/models.rs`):**
    *   Replace direct `HOME`/`XDG_CONFIG_HOME` reads with `config_dir()` returning:
        *   On Android: the `filesDir` path injected once by Kotlin before `UiPrefs::load()` (fallback: `std::env::temp_dir()`).
        *   On desktop: existing `XDG_CONFIG_HOME` / `HOME` logic unchanged.
3.  **Transport Abstraction (`ui/rpc.rs`, `ui/hud_ipc.rs`):**
    *   On Android, skip `XDG_RUNTIME_DIR/vayu.sock` (`UnixStream`) completely. Connect strictly over TCP (`127.0.0.1:7878` for local Termux daemon, or configured Tailscale HTTPS/TCP endpoint with paired bearer token).
    *   On Android, `hud_ipc.rs` runs in event-only or polling mode without touching desktop overlay handles (`spawn_system_tray` is already stubbed out).
4.  **OS File Pickers & External Intents (`ui/rpc.rs`, `ui/rpc_handlers.rs`):**
    *   Replace desktop `zenity`/`xdg-open` subprocess calls (`pick_native_path`, `open_external`) with `#[cfg(target_os = "android")]` forwarding to the `VayuAndroidBridge` command channel (or Rune's built-in SAF picker / `openUrl` where applicable).

### `VayuAndroidBridge.kt` Interface (Zero UI / Zero State)

`VayuAndroidBridge.kt` exposes a narrow, stateless contract between Kotlin OS drivers and Rust:

*   **Kotlin → Rust Events** (queued into a lock-free channel drained by `ui/` `poll`):
    *   `init(filesDir: String, cacheDir: String, abi: String)` — sets sandbox storage paths before `UiPrefs::load()`.
    *   `onSystemEvent(kind: String, payloadJson: String)` — covers:
        *   `"share_received"` (`text`, `uri`, `mime`, or detached fd path under `filesDir/shared_files/`).
        *   `"voice_transcript"` (`target`: `"mic_send"` | `"voice_test"`, `text`, `ok`, `err`).
        *   `"voice_rms"` (`db` float for waveform bars).
        *   `"adb_pair_status"` (`connected: bool`, `message`).
        *   `"termux_install_done"` (`id`, `ok`, `message`).
        *   `"artifact_file_picked"` (`field_id`, `path`).
*   **Rust → Kotlin Commands** (stateless OS actions invoked on main thread without leaking `Activity`):
    *   `voice_listen(target, lang, stt_provider)` / `voice_stop()` / `voice_speak(text, tts_provider, lang)`.
    *   `bubble_start()` / `bubble_stop()` (controls `BubbleService`).
    *   `termux_run(id, script, label)` (dispatches `RUN_COMMAND` intent).
    *   `self_adb_pair_prompt()` / `open_dev_options()` / `open_ax_settings()`.
    *   `open_html_artifact(artifact_id, http_url, title)` (starts standalone `WebViewActivity`).
    *   `open_external(url)` / `copy_text(text)`.

*   **Crate root lint & safety boundary:** Replace `#![forbid(unsafe_code)]` in `ui/main.rs` with `#![deny(unsafe_code)]`, allowing `unsafe` solely inside `ui/android_jni.rs`. All Rust-to-Kotlin calls invoke static methods on `VayuAndroidBridge.kt` backed by `applicationContext` + `WeakReference<Activity>`, preventing rotation leaks and avoiding a second `JNI_OnLoad`.

### Gradle-Free `mobile/build.sh` Pipeline

1.  **Flags:** `--abi arm64-v8a` (default, release compact APK) | `--abi x86_64` (Waydroid dev smoke test) | `--install` (push via `adb`).
2.  **Pre-flight guards:** Check `ANDROID_NDK_HOME` (or single installed `$ANDROID_HOME/ndk/<ver>`), `cargo-ndk`, `rustup` target (`aarch64-linux-android` or `x86_64-linux-android`), and free disk `>= 6 GB` on `/home`.
3.  **Compile Rust `.so`:**
    *   `cargo ndk -t <abi> -o mobile/build/jniLibs build --release --manifest-path ui/Cargo.toml --lib`
    *   Run `llvm-strip --strip-debug` on the staged `.so` (preserving host `target/` symbols).
4.  **Compile Kotlin:**
    *   Compile only the core `dev.rune.*` host sources (from Cargo's pinned Rune checkout, verifying zero `androidx.*` imports) + `VayuAndroidBridge.kt` + retained thin OS driver `.kt` files using `kotlinc`.
5.  **Package & Align:**
    *   `aapt2` compile/link `AndroidManifest.xml` + resources -> `d8` dex -> bundle `lib/<abi>/libvayu_ui.so` uncompressed -> **`zipalign -P 16 4`** (Android 15+ 16 KiB direct-mmap compatibility with `android:extractNativeLibs="false"`) -> `apksigner` (v1+v2+v3).

--------------------------------------------------------------------------------

## Alternatives Considered

### Alternative A: Maintain Dual UIs (Rune Desktop + 16,009-Line Kotlin Android)

*   **Pros**: Zero NDK download or JNI boundary work; existing Kotlin APK stays unchanged.
*   **Cons**: Every UI change (Dots, unified Agents/Swarm hub, Markdown/OpenUI plugins, Swarm orbit fixes) must be built, styled, and debugged twice across Rust and Kotlin, leading to continual feature drift.
*   **Reason for Rejection**: Rejected by author: Consolidating UI, state, and RPC logic inside `ui/` removes ~12,000+ lines of duplicate Kotlin and keeps desktop and Android feature-identical.

### Alternative B: `rune android build` + Gradle Wrapper

*   **Pros**: Uses Rune's built-in packaging CLI directly.
*   **Cons**: Introduces Gradle daemon/wrapper caches (~500 MB–1 GB on disk) and requires replicating custom Android manifest services (`BubbleService`, `VayuAccessibilityService`, `VayuFileProvider`, `TermuxProbeReceiver`, `AdbPairReceiver`) inside Gradle scripts.
*   **Reason for Rejection**: Rejected by author: Core `dev.rune.*` host files at rev `fe9b5cf` have zero `androidx.*` imports, so extending the existing Gradle-free `mobile/build.sh` (`cargo-ndk` + `kotlinc`/`d8`/`zipalign`/`apksigner`) keeps builds lighter and simpler.

### Alternative C: Zero-`unsafe` Loopback NDJSON Bridge Between Kotlin and Rust

*   **Pros**: Keeps `#![forbid(unsafe_code)]` across all of `ui/`.
*   **Cons**: Requires an ephemeral `127.0.0.1` port + per-launch token handshake before `filesDir` is available to `UiPrefs::load()`, adds socket lifecycle failure modes across Android background kills, and creates async startup races before the first frame.
*   **Reason for Rejection**: Rejected by author: Standard static JNI exports (`Java_dev_vayu_bubble_VayuAndroidBridge_*`) isolated inside `ui/android_jni.rs` give synchronous pre-frame path initialization with zero extra sockets.

### Alternative D: Render `BubbleService` Floating Pill with a Second Rune Surface

*   **Pros**: Reuses Rune orb rendering for the overlay pill.
*   **Cons**: Keeps a second Vulkan/GLES `SurfaceView` and Rune runtime alive over other apps, raising idle RAM/battery usage and risking compositor flicker on OEM skins (HyperOS).
*   **Reason for Rejection**: Rejected by author: Keep `BubbleService.kt` as lightweight native Android Views and launch/focus `RuneActivity` on tap.

### Alternative E: Launch HTML Artifacts in Chrome Custom Tabs / System Browser

*   **Pros**: Deletes `ArtifactWebView.kt` completely.
*   **Cons**: Breaks custom JS bridge callbacks (`pickFile`/`openFile` via SAF) and local `127.0.0.1:7878` session-token wiring required by Vayu HTML artifacts.
*   **Reason for Rejection**: Rejected by author: Launch a thin standalone `WebViewActivity` via `Intent` from `VayuAndroidBridge.kt` so HTML artifacts keep full JS bridge functionality without overlapping Rune's `SurfaceView`.

### Alternative F: Link Upstream `ajac-zero/openui-rune` Crate Directly

*   **Pros**: 82/82 OpenUI catalog components without writing a custom subset parser.
*   **Cons**: Pins a different Rune git revision (`1c5cbf66` vs. Vayu's `fe9b5cf`) and pulls heavy dependencies (`web-browser`, `pdf-preview`, `hunspell`, `spellcheck`, `ureq`, `resvg`, `image`), bloating APK size and risking duplicate Rune runtimes.
*   **Reason for Rejection**: Keep Vayu's bounded pure-Rust `ui/openui_view.rs` subset renderer with Markdown as the primary default until upstream aligns with Vayu's pinned Rune revision.

### Alternative G: Point `CARGO_TARGET_DIR` at `/tmp`

*   **Pros**: Avoids writing temporary build artifacts to `/home`.
*   **Cons**: `/tmp` on this host is a `7.7 GB` `tmpfs` backed by RAM; linking a full Rune release `.so` alongside host dependencies risks OOM or `ENOSPC`.
*   **Reason for Rejection**: Keep `CARGO_TARGET_DIR` on `/home` (now `20 GB` free) with stripped dev dependencies and a single installed NDK version.

--------------------------------------------------------------------------------

## Non-Functional Requirements

*   **APK Size & Build Profile:** Android release builds use `opt-level = "z"`, `lto = "thin"`, `codegen-units = 1`, and `strip = true` (targeting `arm64-v8a` APK `< ~10 MB`), with `lib/arm64-v8a/libvayu_ui.so` stored uncompressed and aligned via `zipalign -P 16 4` (`android:extractNativeLibs="false"`).
*   **Memory & Lifecycle Safety:** `ui/android_jni.rs` never stores global `Activity` references; UI intents read from a `WeakReference<Activity>`, background operations use `applicationContext`, and `RuneActivity` retains the live `Runtime<S>` across configuration changes.
*   **Security:** Daemon connections over TCP remain restricted to loopback `127.0.0.1:7878` or private Tailscale Serve with paired `Authorization: Bearer` tokens; `VayuAndroidBridge` logs never print bearer tokens or API keys.
*   **Rollout & Rollback:** Keep existing Kotlin UI files intact until the Rune `.so` APK passes `--abi x86_64` Waydroid and `--abi arm64-v8a` phone smoke checks; if regressions appear, revert the build script flag or branch without losing daemon/CLI compatibility.

--------------------------------------------------------------------------------

## Detailed Implementation Plan

All changes run in **two gated phases** so the existing Kotlin APK stays buildable until the Rune `.so` APK passes Waydroid (`x86_64`) and phone (`arm64-v8a`) smoke checks. Every created/modified source file must stay under `700` lines.

### Phase 1 — Toolchain, Rust `cdylib`, JNI Shim & Gradle-Free Build

#### 1. Local Toolchain Prerequisites (Host Setup)

*   Install one Android NDK release (e.g., `$ANDROID_HOME/ndk/<single-version>`) via `sdkmanager`, verifying `/home` stays well above `6 GB` free.
*   Install `cargo-ndk` (`cargo install cargo-ndk --locked`).
*   Add `x86_64-linux-android` (`rustup target add x86_64-linux-android`) alongside the already-installed `aarch64-linux-android` target for Waydroid testing.

#### 2. `ui/Cargo.toml` *(Modify)*

*   **Type / Scope**: Rust crate manifest.
*   **Proposed Changes**:
    *   Add `[lib]` section (`name = "vayu_ui"`, `path = "lib.rs"`, `crate-type = ["cdylib", "rlib"]`) alongside existing `[[bin]] vayu-ui` (`path = "main.rs"`).
    *   Keep `desktop-shell`, `dbus`, and `x11` gated under `[target.'cfg(not(target_os = "android"))'.dependencies]` (already applied).
    *   Update `[profile.release]` to `opt-level = "z"`, `lto = "thin"`, `codegen-units = 1`, `strip = true` (targeting `arm64-v8a` APK `< ~10 MB`).

#### 3. `ui/lib.rs` *(Create)* & `ui/main.rs` *(Modify)*

*   **Type / Scope**: Rust shared library root + thin desktop/Android entrypoints.
*   **Proposed Changes**:
    *   Move shared `mod ...;` declarations and `App` construction helper (`build_main_app_spec()`) into `ui/lib.rs`.
    *   Replace `#![forbid(unsafe_code)]` with `#![deny(unsafe_code)]` at crate root so only `ui/android_jni.rs` may opt into `#[allow(unsafe_code)]`.
    *   Keep desktop CLI flags (`--snap`, `--hud-only`, `--no-hud`, `--annotate-demo`) inside `ui/main.rs`.
    *   Expose `#[cfg(target_os = "android")] pub fn android_start()` and invoke `rune::android_main!(android_start)` inside `ui/lib.rs`. Root view pads with `cx.safe_area()` and `cx.keyboard_inset()`.

#### 4. `ui/android_jni.rs` *(Create)*

*   **Type / Scope**: Isolated Android JNI boundary (`#[cfg(target_os = "android")]`, `#![allow(unsafe_code)]`).
*   **Proposed Changes**:
    *   Export standard ART-discovered symbols (never defining a second `JNI_OnLoad`):
        *   `Java_dev_vayu_bubble_VayuAndroidBridge_nativeInit(env, cls, files_dir, cache_dir, abi)` — stores Android sandbox paths in `OnceLock` before `UiPrefs::load()`.
        *   `Java_dev_vayu_bubble_VayuAndroidBridge_nativeOnSystemEvent(env, cls, kind, payload_json)` — pushes events onto a thread-safe queue drained by `ui/` `poll`.
        *   `Java_dev_vayu_bubble_VayuAndroidBridge_nativeSetActivityActive(env, cls, active)` — tracks whether `WeakReference<Activity>` is usable without storing any `Activity` pointer in Rust.
    *   Provide safe Rust helper `dispatch_android_cmd(cmd: &str, payload_json: &str) -> bool` invoking static methods on `VayuAndroidBridge.kt` via cached `JavaVM*` + global class ref only (never `Activity` refs).

#### 5. `ui/models.rs` *(Modify)*

*   **Type / Scope**: Config path resolution.
*   **Proposed Changes**:
    *   Add `config_dir() -> PathBuf` returning `android_jni::files_dir()` on Android (falling back to `std::env::temp_dir()`), and existing `XDG_CONFIG_HOME` / `HOME` resolution on desktop.
    *   Route `UiPrefs::load()` and `UiPrefs::save()` through `config_dir()`.

#### 6. `ui/rpc.rs` & `ui/hud_ipc.rs` *(Modify)*

*   **Type / Scope**: Transport & OS action abstraction.
*   **Proposed Changes**:
    *   Guard `unix_socket_path()` and `UnixStream::connect` with `#[cfg(all(unix, not(target_os = "android")))]` so Android connects solely via TCP (`127.0.0.1:7878` or configured Tailscale endpoint with paired bearer token).
    *   In `open_external(url)` and `pick_native_path(folder)` on Android, forward `"open_external"` and `"pick_file"` / `"pick_folder"` commands to `android_jni::dispatch_android_cmd`.
    *   Skip desktop overlay handle wiring in `hud_ipc.rs` on Android (keep `poll`-driven event draining).
    *   Remove unused `std::process::Command` import warnings on Android.

#### 7. `ui/rpc_handlers.rs` *(Modify / Split if over 700 lines)*

*   **Type / Scope**: RPC worker (`ui/rpc_handlers.rs` is currently at `700` lines).
*   **Proposed Changes**:
    *   Split Dot/Route RPC handlers into `ui/rpc_dots.rs` *(Create)* before adding Android bridge event handling so every file stays well under `700` lines.
    *   On Android, route `VoiceListen`, `VoiceSpeak`, `PickFile`, `PickFolder`, `StageScreenCapture`, and HTML artifact open requests through `android_jni::dispatch_android_cmd` instead of desktop daemon/subprocess calls.

#### 8. `mobile/src/dev/vayu/bubble/VayuAndroidBridge.kt` *(Create)*

*   **Type / Scope**: Stateless Kotlin bridge singleton (`object VayuAndroidBridge`).
*   **Proposed Changes**:
    *   Hold `applicationContext` (`Context`) and `WeakReference<Activity>` (cleared on `onDestroy` / updated on `onResume`); zero UI views, zero app state, zero JSON models.
    *   On init (before `RuneActivity` loads first frame), call `System.loadLibrary("vayu_ui")` and `nativeInit(filesDir, cacheDir, abi)`.
    *   Expose static `@JvmStatic` dispatch target called from `ui/android_jni.rs`: `handleCommand(cmd: String, payloadJson: String)` routing to `VoiceEngine`, `BubbleService`, `TermuxBridge`, `SelfAdbPairManager`, `VayuAccessibilityService` settings intent, `WebViewActivity`, clipboard, and external URL `Intent`.
    *   Forward OS callbacks (`ShareController`, `VoiceEngine`, `TermuxProbeReceiver`, `AdbPairReceiver`) to `nativeOnSystemEvent(kind, payloadJson)`.

#### 9. `mobile/src/dev/vayu/bubble/WebViewActivity.kt` *(Create)*

*   **Type / Scope**: Standalone thin Activity hosting `ArtifactWebView.kt`.
*   **Proposed Changes**:
    *   Accepts `Intent` extras (`artifact_id`, `http_url`, `title`).
    *   Preserves custom JS bridge (`pickFile`/`openFile` via SAF) and local `127.0.0.1:7878` session-token wiring with zero overlap against Rune's `SurfaceView`.

#### 10. `mobile/AndroidManifest.xml` *(Modify)*

*   **Type / Scope**: Android manifest.
*   **Proposed Changes**:
    *   Keep all existing permissions, `<queries>`, `BubbleService`, `VayuAccessibilityService`, `TermuxProbeReceiver`, `AdbPairReceiver`, and `VayuFileProvider`.
    *   Add `dev.rune.RuneActivity` (`exported="true"`, `launchMode="singleTop"`, `configChanges="orientation|screenSize|screenLayout|keyboardHidden|uiMode|density"`, `windowSoftInputMode="adjustNothing"`, `<meta-data android:name="dev.rune.lib_name" android:value="vayu_ui" />`) as the `MAIN`/`LAUNCHER` + `ACTION_SEND`/`ACTION_SEND_MULTIPLE` entry point (or behind a temporary alias while Phase 1 validates).
    *   Register `dev.vayu.bubble.WebViewActivity` (`exported="false"`).
    *   Keep `android:extractNativeLibs="false"` and verify 16 KiB `zipalign -P 16 4`.

#### 11. `mobile/build.sh` *(Modify)*

*   **Type / Scope**: Gradle-free APK packaging script.
*   **Proposed Changes**:
    *   Add flags `--abi <arm64-v8a|x86_64>` (default `arm64-v8a`) and `--mode <rune|legacy>` (default `legacy` until Phase 2 flips it to `rune`).
    *   Pre-flight checks: single NDK path, `cargo-ndk`, required `rustup` target, free disk `>= 6 GB`.
    *   Invoke `cargo ndk -t "$ABI" -o "$BUILD_DIR/jniLibs" build --release --manifest-path ui/Cargo.toml --lib`.
    *   Run `llvm-strip --strip-debug` on staged `libvayu_ui.so` (leaving host `target/` unstripped).
    *   Locate pinned Rune checkout's `crates/rune/android/src/main/java/dev/rune/` core 7 files (`RuneActivity.kt`, `RuneView.kt`, `RuneInputConnection.kt`, `RuneSelectionOverlay.kt`, `RuneClipboard.kt`, `RunePhotoPicker.kt`, `RuneShare.kt`), verify zero `androidx.*` imports, and compile them with `VayuAndroidBridge.kt`, `WebViewActivity.kt`, and the 16 retained OS driver `.kt` files via `kotlinc`.
    *   Package `lib/$ABI/libvayu_ui.so` **uncompressed** inside APK, align with **`zipalign -P 16 4`**, and sign with `apksigner` (v1+v2+v3).

#### 12. Retained Thin Kotlin OS Drivers *(Retain unchanged or minimal JNI hookup — 17 files)*

*   `AdbPairReceiver.kt`, `ArtifactWebView.kt`, `AudioLoopbackBridge.kt`, `BubbleService.kt`, `BubbleVoice.kt`, `DaemonClient.kt` *(trimmed later to bubble-only RPCs or routed through `VayuAndroidBridge`)*, `DeviceGpuProbe.kt`, `LocalBridgeServer.kt`, `SelfAdbHelper.kt`, `SelfAdbPairManager.kt`, `ShareController.kt` *(trimmed to intent/`content://` fd handoff)*, `SharedFiles.kt`, `TermuxBridge.kt`, `TermuxProbeReceiver.kt`, `VayuAccessibilityService.kt`, `VayuFileProvider.kt`, `VoiceEngine.kt`.

---

### Phase 2 — Post-Verification Cleanup (Delete ONLY After Smoke Checks Pass)

Flip `--mode rune` as default in `mobile/build.sh` and delete the **33 duplicate Kotlin UI/state/RPC files** (~12,000+ lines):

*   `AgentsView.kt`, `ArtifactClient.kt`, `ArtifactJobCard.kt`, `ArtifactPanel.kt`, `ArtifactRunnerView.kt`, `ArtifactsController.kt`, `ArtifactsView.kt`, `BottomPicker.kt`, `CatalogStore.kt`, `ChatController.kt`, `ChatMarkdown.kt`, `ComposerSheets.kt`, `DeviceSetupView.kt`, `DotClient.kt`, `DotsView.kt`, `InferenceCatalog.kt`, `LiveSettingsView.kt`, `MainActivity.kt`, `MainActivityRoot.kt`, `Models.kt`, `NavIcons.kt`, `OpenUiView.kt`, `OrchestrationTab.kt`, `PluginsView.kt`, `SessionsController.kt`, `SettingsTabsView.kt`, `SidebarViews.kt`, `SkillsController.kt`, `SwarmConfigView.kt`, `SwarmController.kt`, `SwarmView.kt`, `UiComponents.kt`, `VoiceController.kt`.

Update `docs/platforms.md` and `mobile/README.md` to reflect Rune-primary Android architecture and `--abi x86_64` Waydroid testing.

---

### Verification Plan

*   **Desktop Regression:** `cargo test --workspace --offline` and `cargo test --manifest-path ui/Cargo.toml --offline` must pass after `lib.rs` split.
*   **Android Cross-Compile Check:** `cargo check --manifest-path ui/Cargo.toml --target aarch64-linux-android` and `--target x86_64-linux-android` pass with zero errors.
*   **APK Build & Size Budget:**
    *   `./mobile/build.sh --mode rune --abi arm64-v8a` produces signed APK `< ~10 MB` (report exact size and `libvayu_ui.so` size).
    *   Verify `zipalign -c -P 16 4 mobile/build/vayu-bubble.apk` passes.
    *   Verify `unzip -l` confirms `lib/arm64-v8a/libvayu_ui.so` is `Stored` (uncompressed).
*   **Waydroid Smoke Test (`x86_64`):** `./mobile/build.sh --mode rune --abi x86_64 --install`, confirm cold launch renders Chat respecting safe area, connects to TCP daemon, toggles `MD`/`OpenUI`, opens Settings → Agents & Swarm (`Agents | Dots | Swarm`), and survives rotation without crash (`adb logcat -s Rune`).
*   **Phone Smoke Test (`arm64-v8a`):** Install on phone, verify Mic → `firstmate` grace cancel, `BubbleService` overlay pill tap-to-open, `VayuAccessibilityService` `:7880`, `WebViewActivity` HTML artifact launch, and `ACTION_SEND` share handoff before running Phase 2 deletion.
*   **Line-Count & Safety Check:** Confirm every modified/created file is `< 700` lines and `grep -rn "unsafe " ui/` hits **only** `ui/android_jni.rs`.

--------------------------------------------------------------------------------

*Drafted with EGM*
