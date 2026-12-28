# Contributing

Issues and pull requests are welcome in English or Spanish. *Puedes escribir en español.*

**Reporting a bug.** Say your Windows version, what you did and what you expected. `wakerd-probe.exe check` gives details per account: it never prints the token, but it does print PR titles and repo names, so read it before pasting. Never paste a token.

**Before a pull request:**

```
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- For anything bigger than a fix, open an issue first.
- Code comments and test names are in Spanish; follow the file you are in.
- `crates/core` has no interface and no `unsafe`. Test adapters with a fake `Transport`, not the network.
- New interface text needs all six languages. A machine translation is fine if you say so.
- Wakerd asks for the fewest permissions it can. A change that needs one more has to justify it.
- For changes to the interface, go through [PRUEBAS.md](PRUEBAS.md) and add a screenshot made with `--demo`.

Contributions are published under the [MIT license](LICENSE).
