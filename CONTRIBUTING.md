# Contributing to Vayu

Thanks for taking the time to improve Vayu. Please keep changes focused and describe the user-visible behavior they affect.

## Before opening a pull request

1. Check existing issues and pull requests for related work.
2. For platform-specific changes, read the matching guide under `.agents/` and note the OS, architecture, and tool versions used.
3. Keep credentials, screen contents, audio, personal paths, and machine-specific logs out of commits and issue attachments.
4. Explain compatibility or migration effects when changing config, RPC, storage, or platform behavior.

## Build and validation

Use the Rust toolchain and platform prerequisites documented in the repository. From the repository root, run the checks that cover your change, for example:

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
```

Some crates are standalone or feature-gated; see their manifests and `.github/workflows/ci.yml` for the relevant commands. For documentation or site changes, run the site build from `site/` when Node dependencies are available. Report checks you could not run and why. Avoid benchmarking on shared or constrained hardware unless the benchmark is the subject of the change; label platform and environment for any results.

## Pull requests

- State the problem, the approach, and any trade-offs.
- Include focused tests or reproducible validation evidence.
- Link related issues and note user-facing changes.
- Keep unrelated formatting or generated files out of the diff.
- Do not include secrets, private screen/audio data, or unredacted logs.

Maintainers may ask for changes or additional validation before merging. Opening a pull request does not guarantee acceptance.
