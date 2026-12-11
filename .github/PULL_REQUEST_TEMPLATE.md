## Summary

<!-- What changed and why. Link the issue if there is one. -->

## Type of change

- [ ] Bug fix
- [ ] New feature
- [ ] Documentation
- [ ] Build / CI

## Verification

```bash
cargo fmt -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

<!-- Paste the command you ran against a real registry and the resulting output. -->

## Checklist

- [ ] No credentials or generated artifacts committed
- [ ] README / config template updated if behavior changed
- [ ] Progress and `-q` behavior still work
