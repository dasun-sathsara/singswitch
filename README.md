# SingSwitch (Blood)

A guarded sing-box profile switcher for macOS, written in
[Blood](https://github.com/blood-lang/blood) 0.0.28. It ports the Rust SingSwitch app: a
menu-bar app and window (Connections, Editor, Logs, Nodes, Settings), plus the `singswitch` CLI
that the app drives as its worker.

The Rust original is `../singswitch`. Both install the same system layout
(`/usr/local/etc/sing-box`, `/var/log/sing-box`, `/usr/local/libexec/singswitch/sing-box`,
`app.lexiflix.singswitch-daemon`; see `docs/architecture.md`), so one can replace the other on
a machine without rewriting profiles.

## Requirements

- macOS 13 or later (Apple silicon for the bundled sing-box release).
- Blood 0.0.28 on `PATH` (pinned in `workspace.blood`).
- `curl`, `shasum`, `codesign` from macOS; `make` and bash for the build scripts.

Windows support is out of scope; see `docs/architecture.md`.

## Build and run

```sh
make check          # blood check + lint + test over the workspace
make build          # target/singswitch and target/singswitch-app (release)
make snap           # render the main views to target/snaps/*.png
make bundle         # dist/SingSwitch.app (binaries, Studio Feixen/Geist fonts, pinned sing-box, ad-hoc signed)
make install        # copy the bundle to /Applications and install the daemon/sudoers rules (asks for sudo)
make uninstall      # remove the app, CLI, daemon, and sudoers file
```

Run straight from the build tree:

```sh
./target/singswitch --help
./target/singswitch status --json
./target/singswitch-app          # add --background to start in the tray only
```

`SINGSWITCH_CLI=/path/to/singswitch` points the app at another worker during development;
`SINGSWITCH_FONTS_DIR=/path/to/fonts` overrides the bundled fonts. `make build` stages the locally
licensed Studio Feixen Standard cut from `~/Home/config/personal/custom-fonts` when present
(and falls back to the bundled Geist faces otherwise).

## Layout

| Path | Package | Role |
| --- | --- | --- |
| `pkg/singswitch` | `singswitch` | Headless core: profiles, JSON-preserving edits, validation, activation, launchd, logs, Clash API, updates, doctor |
| `pkg/singswitch/mac` | `singswitch.mac` | Native AppKit glue behind a C ABI: `NSStatusItem` tray, Dock policy, login item |
| `apps/singswitch` | `singswitch-cli` | `singswitch` CLI and JSON worker |
| `apps/singswitch-app` | `singswitch-app` | `ui.app.Runner` GUI and tray |

## Docs

- `docs/architecture.md` — process model, core API, security choices, the macOS-native tray.
- `docs/cli-json.md` — the public `--json` contract and app-driven commands.
- `AGENTS.md` — engineering rules and Blood pitfalls for this repository.

## License

MIT. The icon and font licenses are in `assets/`.
