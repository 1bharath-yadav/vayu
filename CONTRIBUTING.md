# Contributing

Thanks for helping. Small, focused changes are easiest to review.

## Before you start

- Check the open issues and pull requests so work is not done twice.
- For platform work, read the guide for that system under `.agents/`.
- Never commit keys, screen contents, recordings, personal paths or logs from your machine.

## Check your change

```bash
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
```

The desktop app and live mode are built separately:

```bash
cargo test --manifest-path ui/Cargo.toml
cargo test --manifest-path live/Cargo.toml
```

For installer changes, check the syntax (`bash -n ops/*.sh`) and run `shellcheck` if you have it. For documentation, build the site:

```bash
cd site && npm ci && npm run build
```

If you change commands or options, update `SKILL.md` (CI compares it with the program) and the [command reference](site/src/content/docs/reference/cli.mdx).

CI also limits folder depth to three levels, except under `mobile/` and `site/`.

## Writing documentation

Write for someone who has not used Vayu before. Use everyday words, explain a technical term the first time, and only document what you have checked.

## Pull requests

Say what was wrong, what you changed, and how you tested it. Mention anything you could not test, and which platforms you tried. Note any change to settings, stored files or the network protocol.
