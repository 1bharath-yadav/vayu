# Privacy

Vayu runs on your own devices. It has no account and no Vayu-run server. Data leaves your device only through services you choose.

## Your screen

Reading the screen means taking a picture of it or asking the system what is on it. `--save` writes the picture to the file you name. On Android, the app passes the contents of the current window to Termux over a connection inside the phone (`127.0.0.1:7880`), protected by your token. The service may keep recent readings while a session is running.

## Agents

When you ask an agent something, your text and any screen content it needs go to that agent, and from there to the company behind it, under their terms.

## Voice

| You use | Where your audio or text goes |
| --- | --- |
| `sherpa-onnx`, `moonshine`, `whisper-cli` | Stays on your device |
| Ollama on this machine | Stays on your device |
| Ollama on another machine | To that machine |
| Sarvam, Gemini Live, OpenAI Realtime | To that company |

In live mode with Gemini or OpenAI, **pictures of your screen** are sent as well as your audio.

## What is stored

Chat history, agent workers, jobs, approval rules, logs, saved screenshots and keys stay on your disk until you delete them:

| System | Folders |
| --- | --- |
| Linux, Android | `~/.config/vayu`, `~/.local/state/vayu` |
| Windows | `%APPDATA%\vayu`, `%LOCALAPPDATA%\vayu` |

Uninstalling keeps them. Deleting them does not remove anything already sent to another company; use that company's account controls.

Do not share settings files or logs without checking them for secrets.

## Permissions

Screen capture, accessibility, microphone, camera, clipboard and input all depend on permissions you grant in your operating system. Take a permission away to stop that feature.

To report a privacy or security problem, follow [SECURITY.md](SECURITY.md).
