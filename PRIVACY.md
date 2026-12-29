# Privacy and data flows

Vayu is a local automation tool. Screen, accessibility, command, and audio data are handled by the components and providers you enable. This page describes the intended paths; individual operating systems and integrations may add their own collection or retention behavior.

## Screen and accessibility data

`observe` may capture a screen image, read accessibility labels, or run local OCR/perception adapters. `--save` writes an image to the path you choose. Fast AX on Android returns the active window's accessibility tree to the local Termux process over bearer-authenticated loopback (`127.0.0.1:7880`). The daemon and UI may retain recent observations in their active session to support the current interaction.

## Commands and agents

`vayu ask`, live sessions, and swarm workers can send prompt text and selected screen context to the coding agent you choose. `run_command` executes commands locally under Vayu's safety and confirmation policy. Swarm metadata, session history, permission rules, configuration, and jobs are stored under Vayu's user configuration/state directories. Review and remove those files when you no longer need them.

## Voice and network providers

Local speech adapters process audio on-device. When you select a remote provider such as Sarvam, Gemini Live, or a remote Ollama endpoint, audio or text is sent to that provider according to its service terms and account settings. Vayu stores provider credentials in its local configuration/secret storage; do not share configuration files or diagnostic output without checking for secrets. TCP daemon access requires a bearer token and exposes only the remote-safe method set.

## Retention and deletion

Vayu does not operate a central Vayu-hosted account service. Local session history, swarm registry, jobs, saved screenshots, logs, and credentials can remain on disk until removed. Use Vayu's session/job cleanup features where available, and remove files from Vayu's config/state directories or the explicit output paths you chose. Deleting local data does not delete information already sent to third-party providers; use their account controls for that.

## Permissions and choices

Screen capture, accessibility, microphone, clipboard, and input capabilities depend on OS permissions and the adapters enabled on your device. Disable an integration or revoke its OS permission to stop that path. For vulnerability reports, use the private process in [SECURITY.md](SECURITY.md) and avoid sending personal or secret data.
