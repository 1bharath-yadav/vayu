# Security

Vayu can read your screen, click, type and run agents, so security reports matter a lot.

## Which versions get fixes

Fixes go into the latest version. Please update before reporting.

## Report a problem privately

**Do not open a public issue** for a problem that is not fixed yet. Use GitHub's private vulnerability reporting on this repository. If that is not available, contact the repository owner privately and ask how to send details.

Include:

- the version or commit, and your operating system
- what someone could do with the problem
- the smallest steps that show it

Leave out API keys, tokens, private keys, screenshots, recordings and other personal data. Clean your logs first.

We will confirm that we received it, check it, and agree with you on a fix and when to make it public.

## What is in scope

Anything about who can command the background service, running commands or artifacts, how secrets are stored, and where screen or audio data goes.

## How Vayu protects you

- On one computer, programs connect through a local socket that only your user can open.
- Over a network, every request needs a secret token. The one exception is pairing, which uses a short-lived code that works once. Codes can only be created from the same machine.
- Clicking, typing and window control are refused over the network.
- On Android, the app and Termux talk over `127.0.0.1:7880` inside the phone, and every request needs the token.
- Risky actions ask first, and password managers, sign-in and banking pages are blocked.

## Limits

- `--yes` skips confirmation prompts (`ask`), but never bypasses blocked apps, blocked titles, or `allow_apps`.
- The safety check matches words and window titles. It reduces accidents; it does not stop a determined program running as your user.
- Artifacts run with your user's rights and are not signed or sandboxed.
- Network connections are not encrypted by Vayu. Use a private network such as Tailscale, never the open internet.
