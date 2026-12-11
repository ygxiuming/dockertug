# Security Policy

## Supported versions

| Version | Supported |
|---|---|
| 1.x | ✅ |
| < 1.0 | ❌ |

## Reporting a vulnerability

Do **not** open a public issue for security problems.

Please report privately using GitHub's *Report a vulnerability* feature on the repository's Security tab, or email the maintainer listed in the git history. Include:

- affected version / commit
- steps to reproduce
- impact (e.g. path traversal, credential disclosure, archive corruption)
- suggested fix if you have one

You should receive an acknowledgement within 72 hours. We will coordinate disclosure and a release before public details.

## Scope notes

- `dockertug.toml` may contain registry credentials. It is excluded by `.gitignore`; do not commit it.
- Cache files under `.dockertug-cache/` are untrusted input from a registry; digest verification happens before they are promoted to blobs.
- Always download release binaries from the official GitHub releases page and verify the `.sha256` file.
