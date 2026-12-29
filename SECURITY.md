# Security policy

## Supported versions

Security fixes are developed against the latest version on the default branch. Upgrade to the latest release before reporting an issue.

## Reporting a vulnerability

Please do not open a public issue for an unpatched vulnerability. Use GitHub's private vulnerability reporting for this repository. Include the affected version or commit, platform, a concise impact description, and a minimal reproduction. Do not attach API keys, bearer tokens, private keys, screenshots, recordings, or other personal data. Redact logs before sharing them.

If private vulnerability reporting is unavailable, contact the maintainers through a private channel listed on the repository owner profile and ask for a secure reporting route.

## Scope and response

Reports involving daemon authentication, local IPC boundaries, command execution, artifact execution, secret storage, or screen/audio data exposure are in scope. Maintainers will acknowledge reports, assess impact, and coordinate a fix and disclosure timeline with the reporter. Please allow time for a fix before public disclosure.

## Security notes

TCP daemon requests are authenticated and limited to the remote-safe RPC method set. Requests require a bearer token, except `pair_exchange`, which requires a short-lived, single-use pairing code; `pair_code` is only available over local IPC. Local Unix socket access is protected by OS file permissions where supported. Android Fast AX and audio use an abstract local socket whose server checks the connecting UID against the `com.termux` package. Keep daemon tokens and provider credentials private.
