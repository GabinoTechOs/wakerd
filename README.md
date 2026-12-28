**English** · [Español](README.es.md)

# Wakerd

Sleeps until it's your turn. A Windows tray app that only shows what is blocked on you in GitHub and GitLab.

<p>
  <img src="docs/card-light.png" alt="Glass card showing 4 pending things, light theme" width="340">
  <img src="docs/card-dark.png" alt="The same card in dark theme" width="340">
</p>
<p>
  <img src="docs/list-light.png" alt="Full list, light theme" width="340">
  <img src="docs/list-dark.png" alt="Full list, dark theme" width="340">
</p>

**Status: first release.** Tested on Windows 11 with GitHub. GitLab has automated tests but has not been used against a real server yet.

## What it does

- Shows four things: reviews requested from you, changes requested on your PRs, failed CI on your PRs, and PRs ready to merge.
- Desktop card with the first thing waiting and a counter per type. Drag it anywhere; it remembers its place and can stay on top. It is made of glass: it refracts your wallpaper, without capturing the screen, and ripples when touched.
- Snooze until CI finishes, there is new activity, an hour passes, or tomorrow at 9:00.
- Native notifications, scheduled do not disturb, and muted repos.
- Several accounts on GitHub, GitLab.com and self-hosted GitLab.
- English, Spanish, Italian, Portuguese, French and German.

## Install

1. Download `wakerd-windows-x64.zip` from [the latest release](../../releases/latest).
2. Unzip it into a permanent folder, such as `%LOCALAPPDATA%\Programs\Wakerd`, and open `wakerd.exe`.

The program is not signed, so Windows may show "Windows protected your PC". You can check that the file was built by this repository with [GitHub CLI](https://cli.github.com):

```
gh attestation verify wakerd-windows-x64.zip --repo GabinoTechOs/wakerd
```

If you are happy with it, choose "More info" → "Run anyway". To try it without an account, start it with `--demo`.

To uninstall: turn off "Start with Windows", remove your accounts in Settings, quit from the tray icon, then delete its folder and `%APPDATA%\wakerd`.

| Key | Action |
|---|---|
| `Ctrl+Alt+W` | Show or hide |
| `↑` `↓` `Enter` | Move and open |
| `S` / `C` / `R` | Snooze / copy checkout / refresh |
| `Esc` | Back or hide |

Options: `--demo`, `--background`, `--dark`, `--lang=it`.

## Permissions

| Platform | Token | Permissions |
|---|---|---|
| GitHub | fine-grained | Pull requests, Commit statuses and Actions: *Read-only* |
| GitLab | personal | `read_api` |

A fine-grained token covers a single owner. Add one account per organization. These tokens cannot reach the Checks API, so in private repos the CI status is read from Actions; other CI providers that only publish Checks will not show up.

## Security

- Tokens live in Windows Credential Manager, never in files.
- `%APPDATA%\wakerd` holds settings, accounts and state. It contains PR URLs, including the repo name, but no titles or authors.
- HTTPS only, using the system certificates. Redirects are not followed: the token never leaves its host.
- Links only open if they belong to a configured account.
- Titles are stripped of control and text-direction characters.
- No telemetry and no server of our own.

## Development

You need [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```
cargo test --workspace
cargo build --release
```

- `crates/core`: adapters, state, polling and network. No interface.
- `crates/app`: `wakerd` (tray) and `wakerd-probe` (diagnostics, Spanish only).

To add a language, copy a block in `crates/core/src/i18n.rs`. If a text is missing, it does not compile.

To contribute, read [CONTRIBUTING.md](CONTRIBUTING.md). Please report security problems [privately](SECURITY.md).

## License

[MIT](LICENSE). Interface made with [Slint](https://slint.dev), under its Royalty-free license. The download includes the notices of the other libraries in `THIRD-PARTY-LICENSES.txt`.
