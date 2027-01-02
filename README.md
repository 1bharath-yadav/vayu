<p align="center">
  <img src="packaging/icons/vayu.svg" width="84" alt="Vayu">
</p>

<h1 align="center">Vayu</h1>

<p align="center">
  Let your coding agent, your voice, or a script see and use your screen.<br>
  Runs on Linux, Windows and Android.
</p>

<p align="center">
  <a href="https://github.com/1bharath-yadav/vayu/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/1bharath-yadav/vayu/ci.yml?style=flat-square&label=ci" alt="CI"></a>
  <a href="https://github.com/1bharath-yadav/vayu/releases"><img src="https://img.shields.io/github/v/release/1bharath-yadav/vayu?style=flat-square" alt="Release"></a>
  <img src="https://img.shields.io/badge/platforms-Linux%20%7C%20Windows%20%7C%20Android-2b2b2b?style=flat-square" alt="Platforms">
  <img src="https://img.shields.io/badge/license-MIT-2b2b2b?style=flat-square" alt="MIT">
</p>

<p align="center">
  <a href="https://1bharath-yadav.github.io/vayu/">Documentation</a> &bull;
  <a href="#install">Install</a> &bull;
  <a href="#your-first-five-minutes">First steps</a> &bull;
  <a href="#stay-safe">Safety</a> &bull;
  <a href="#build-from-source">Build</a>
</p>

Vayu is one program, `vayu`, that can read what is on your screen, click and type for you, and pass your requests to a coding agent such as Codex, Claude Code or OpenCode. You can drive it by typing commands, by talking to it, or from the desktop and phone apps.

## What you can do with it

- **Read the screen.** List the text on screen and where it is, or save a screenshot.
- **Use the screen.** Click a button by its label, type, press shortcuts, drag, scroll.
- **Ask an agent.** Send a question to a coding agent you already have installed.
- **Talk to it.** Turn speech into text and text into speech, offline. Or hold a live conversation with Gemini, OpenAI or a local Ollama model that can see your screen.
- **Run several agents at once.** Each one works in its own copy of your Git repository, so they do not overwrite each other. Linux and Android only.
- **Stay in control.** Vayu asks before risky actions and refuses to touch password managers.

## What works where

| | Linux | Windows | Android |
| --- | :---: | :---: | :---: |
| Read the screen, click and type | Yes | Yes | Yes, after [pairing](#android) |
| Ask a coding agent | Yes | Yes | Yes |
| Speech to text and text to speech | Yes | Yes | Yes |
| Live voice conversation | Yes | Not from the command line | Yes |
| Several agents at once | Yes | No | Yes (needs `tmux`) |
| Desktop window list and switching | Yes | List, focus, close | No |
| App with buttons | Desktop app | No, command line only | Phone app |

The full table is in [Platforms](site/src/content/docs/reference/platforms.mdx).

## Install

Every installer can be run again safely. It downloads a release, checks the download against the published SHA-256 checksum, makes sure the new program starts, and keeps the old one as `vayu.previous`.

### Linux

```bash
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash
```

This puts `vayu` and the desktop app `vayu-ui` in `~/.local/bin`, starts a background service, and on Hyprland adds keyboard shortcuts.

Other ways to install:

```bash
# Arch Linux package
git clone https://github.com/1bharath-yadav/vayu.git
cd vayu/packaging/vayu-bin && makepkg -si

# Debian or Ubuntu: download the .deb from the releases page, then
sudo apt install ./vayu_0.5.14_amd64.deb
```

Vayu also needs a few ordinary Linux tools to see and control the screen. The installer tells you which ones are missing. See [Linux](site/src/content/docs/guides/linux-hyprland.mdx#tools-vayu-needs).

### Windows

In PowerShell (no administrator rights needed):

```powershell
irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1 | iex
```

Windows gets the `vayu` command only; there is no desktop app in the download. To read text from the screen, also install Tesseract: `winget install -e --id UB-Mannheim.TesseractOCR`. See [Windows](site/src/content/docs/guides/windows.mdx).

### Android

You need two pieces: the command inside [Termux](https://github.com/termux/termux-app/releases) and the Vayu app.

1. Install Termux from GitHub or F-Droid. The Play Store version is outdated.
2. In Termux, run:
   ```bash
   curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash
   ```
3. Install `vayu-0.5.14-android.apk` from the [releases page](https://github.com/1bharath-yadav/vayu/releases/latest).
4. In the app, open **Settings → Setup → Perception**, tap **Start**, and pair with **Wireless debugging**. Without this step Android does not let any app read or tap the screen.

The step-by-step version, with fixes for common problems, is in [Android](site/src/content/docs/guides/android-termux.mdx).

### Update or remove

On Linux and Android:

```bash
URL=https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh
curl -fsSL $URL | bash -s -- --check       # is there a newer version?
curl -fsSL $URL | bash                     # update
curl -fsSL $URL | bash -s -- --uninstall   # remove; settings are kept
```

On Windows:

```powershell
$s = [scriptblock]::Create((irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1))
& $s -Check
& $s              # update
& $s -Uninstall
```

All installer options are listed in [Install](site/src/content/docs/start/install.mdx).

## Your first five minutes

```bash
vayu status                          # is everything ready?
vayu observe --ascii --limit 40      # what is on the screen?
vayu observe --find "Save"           # where is the word "Save"?
vayu act click-text "Save"           # click it
vayu ask "Explain this folder" --agent codex
```

`observe` and `act` work on their own. `ask` needs the agent you name to be installed and signed in.

Some features (the floating button, live voice, pairing a phone) need the Vayu background service. The Linux and Android installers set it up. Otherwise run `vayu daemon start` in its own terminal.

Commands print short plain text. Add `--json` if another program will read the output.

## Stay safe

Vayu can click and type as you, so treat it with the same care as a person at your keyboard.

- Actions that mention `delete`, `send`, `submit`, `purchase`, `sudo` and similar need your approval first.
- Password managers, sign-in pages, checkout pages and banking pages are blocked.
- `--yes` on a command **skips all of these checks, including the blocked list**. Do not put it in scripts you have not read.
- `vayu daemon abort` stops what is running.
- Cloud voice and live modes send your audio and screen pictures to the provider you choose. Local ones do not.

You can change the rules in `~/.config/vayu/config.toml`. Read [Security](SECURITY.md) and [Privacy](PRIVACY.md) before you open Vayu to other devices or turn on a cloud provider.

## Help

| Question | Read |
| --- | --- |
| How do I set it up on my system? | [Linux](site/src/content/docs/guides/linux-hyprland.mdx) · [Windows](site/src/content/docs/guides/windows.mdx) · [Android](site/src/content/docs/guides/android-termux.mdx) |
| How do I use the apps? | [Desktop app](site/src/content/docs/guides/desktop-app.mdx) · [Approvals](site/src/content/docs/guides/agents-permissions.mdx) |
| How do I talk to it? | [Voice and live mode](site/src/content/docs/guides/voice-live.mdx) |
| How do I run several agents? | [Swarm and Dots](site/src/content/docs/guides/swarm-dots.mdx) |
| What are all the commands and settings? | [Commands](site/src/content/docs/reference/cli.mdx) · [Settings](site/src/content/docs/reference/config.mdx) |
| How does it work inside? | [Architecture](docs/architecture.md) · [Screen coordinates](docs/perception-and-coordinates.md) |

Found a bug? [Open an issue](https://github.com/1bharath-yadav/vayu/issues) with your system, the command you ran and what it printed. Remove tokens and personal text first.

## Build from source

You need a current Rust toolchain. On Debian or Ubuntu, install the [build packages](site/src/content/docs/start/install.mdx#build-from-source) first.

```bash
cargo build --release -p vayu-cli                      # the vayu command
cargo build --release --manifest-path ui/Cargo.toml    # the desktop app (Linux)
bash mobile/build.sh --abi arm64-v8a --install         # the Android app
cargo test --workspace                                 # tests
```

| Folder | What is in it |
| --- | --- |
| `cli/` | The `vayu` command and the background service |
| `core/` | Settings, safety rules, messages between parts |
| `platform/` | Screen and input code for Linux, Windows and Android |
| `perception/` | Finding text and positions on screen |
| `voice/`, `live/` | Speech, and live conversations |
| `swarm/` | Running several agents |
| `ui/`, `mobile/` | Desktop app and Android app |
| `ops/`, `packaging/` | Installers and packages |
| `site/`, `docs/` | Documentation |

See [CONTRIBUTING.md](CONTRIBUTING.md) before sending a change.

## Credits

- [Firstmate](https://github.com/kunchenguid/firstmate) for the multi-agent and Git worktree workflow.
- [anomalyco/rune](https://github.com/anomalyco/rune) for the interface library used on desktop and Android.

Licensed under the [MIT License](LICENSE).
