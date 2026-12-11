# Contributing to dockertug

Thanks for helping improve dockertug. This document follows the structure of Google's open-source contribution templates: ground rules, workflow, and review expectations.

## Ground rules

- Be respectful. See [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
- Keep changes focused. One PR per issue/feature.
- Do not commit credentials, tokens, generated binaries, cache data, or local config files. `.gitignore` covers the usual suspects.

## Development setup

```bash
git clone https://github.com/ygxiuming/dockertug.git
cd dockertug
cargo build
cargo test
```

For Chinese networks, the repository ships `.cargo/config.toml` pointing to a sparse crates mirror. Delete or override it if you prefer crates.io.

## Before opening a PR

```bash
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

If you changed download or packaging behavior, include a reproducible command and, where possible, a real `docker load` verification result.

## Commit messages

Use short imperative subjects: `Add socks5 proxy support`, `Fix resume when server ignores Range`.

## What reviewers look for

- Behavior verified against a real registry (or a documented mock)
- No new unconditional `unwrap()` on network input
- Errors propagate through `anyhow` instead of `process::exit`
- Progress/quiet behavior still works
- Documentation updated when CLI or config changes

## Reporting bugs

Open an issue with the output of `dockertug --version`, the exact command, platform, and full stderr. Redact credentials and tokens.
