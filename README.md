**English** · [Español](README.es.md)

# Wakerd

![Wakerd. Sleeps until it's your turn. A glass card on the desktop says that 4 things are waiting for you.](docs/cover-en.png)

![The glass card appears on the desktop, then opens the list of pull requests and merge requests waiting for you.](docs/media/wakerd-demo.gif)

[![CI](https://github.com/GabinoTechOs/wakerd/actions/workflows/ci.yml/badge.svg)](https://github.com/GabinoTechOs/wakerd/actions/workflows/ci.yml)

Wakerd is a small Windows app that shows the pull requests waiting for **you** in GitHub and GitLab, and nothing else.

## The problem

GitHub and GitLab notify you about everything: comments, mentions, bots, builds that went fine. The review a teammate has been waiting on since yesterday looks the same as the rest, so it gets buried. You end up opening the site several times a day just to ask "is anyone waiting for me?".

![On the left, a long column of notifications. On the right, Wakerd's list with only the 4 that need you.](docs/problem-en.png)

Wakerd answers that question from your desktop. It only shows four things:

| | What it means |
|---|---|
| **Waiting for your review** | Someone cannot continue until you look at their PR |
| **Changes requested** | Your PR was reviewed and the next step is yours |
| **CI failed** | Your PR is broken |
| **Ready to merge** | Your PR is approved and only needs the button |

When nothing is waiting, the card shrinks to one line and tells you so.

## How it looks

**A glass card on your desktop.** It shows the first thing waiting and a counter per type. It bends the light of your wallpaper and ripples like water when you touch it. Drag it anywhere or pin it on top.

<p>
  <img src="docs/ripple.webp" alt="The light card: a water ripple crosses the glass when touched" width="400">
  <img src="docs/card-dark.png" alt="The same card in dark theme" width="400">
</p>

**The full list, one click away.** Open the PR, copy the checkout command, or snooze it until CI finishes, there is new activity, an hour passes, or tomorrow at 9:00.

<p>
  <img src="docs/list-light-en.png" alt="Full list, light theme" width="400">
  <img src="docs/list-dark-en.png" alt="Full list, dark theme" width="400">
</p>

It also has:

- Native notifications, with scheduled do not disturb and muted repos.
- Several accounts at once: GitHub, GitLab.com and self-hosted GitLab.
- English, Spanish, Italian, Portuguese, French and German.
- No telemetry and no server of its own. Your token stays in Windows Credential Manager.

**Status: first version.** Tested on Windows 11 with GitHub. GitLab was checked against the live gitlab.com API without a token (public projects, GraphQL shapes, pagination, 401/404). Authenticated GitLab paths still need a `read_api` token; see `cargo run -p wakerd-core --example gitlab_probe`.

## Install

1. Download `wakerd-windows-x64.zip` from [Releases](../../releases). If there is none yet, [build it yourself](#development).
2. Unzip it into a permanent folder, such as `%LOCALAPPDATA%\Programs\Wakerd`, and open `wakerd.exe`.

The program is not signed, so Windows may show "Windows protected your PC". Options and costs are in [docs/smartscreen.md](docs/smartscreen.md). You can check that the file was built by this repository with [GitHub CLI](https://cli.github.com):

```
gh attestation verify wakerd-windows-x64.zip --repo GabinoTechOs/wakerd
```

If you are happy with it, choose "More info" → "Run anyway". To try it without an account, start it with `--demo` or set `WAKERD_DEMO=1`.

To uninstall: turn off "Start with Windows", remove your accounts in Settings, quit from the tray icon, then delete its folder and `%APPDATA%\wakerd`.

## Shortcuts

| Key | Action |
|---|---|
| `Ctrl+Alt+W` | Show or hide |
| `↑` `↓` `Enter` | Move and open |
| `S` / `C` / `R` | Snooze / copy checkout / refresh |
| `Esc` | Back or hide |

Options: `--demo` (or `WAKERD_DEMO=1`), `--background`, `--dark`, `--lang=it`.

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
