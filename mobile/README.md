# Vayu for Android

The Android app (`dev.vayu.bubble`). It shows the same screens as the desktop app and adds what only Android can do: the floating button, voice, the camera and code scanner, and screen access. The Kotlin code here is a thin shell around the shared Rust interface in `ui/`.

To **use** Vayu on a phone, read the [Android guide](../site/src/content/docs/guides/android-termux.mdx). This page is for building the app.

## Build and install

You need the Android SDK and NDK, and a current Rust toolchain. Gradle is not used.

```bash
bash mobile/build.sh --abi arm64-v8a --install
```

| Option | Meaning |
| --- | --- |
| `--abi arm64-v8a` or `x86_64` | Which processor to build for. Use `x86_64` for Waydroid on a PC |
| `--install` | Install on the connected device |
| `--mode rune` | The current interface (default) |
| `--mode legacy` | The older Kotlin interface |

## Test against your computer

```bash
adb reverse tcp:7878 tcp:7878
vayu daemon start --tcp 127.0.0.1:7878 --allow-prompt
vayu pair --remote
```

## Signing

Local builds use `~/.config/vayu/vayu-release.keystore`. CI uses the secrets `VAYU_ANDROID_KEYSTORE_B64`, `VAYU_KEYSTORE_PASS` and `VAYU_KEY_ALIAS`, so that app updates from CI and from your machine are signed with the same key. Keep the keystore safe: without it, users must uninstall before they can update.

## Notes

- The folder depth limit used elsewhere in the repository does not apply under `mobile/`.
- The icon source is `mobile/ic_chakra.svg`.
