# SingSwitch

A guarded sing-box profile switcher for macOS, written in
[Blood](https://github.com/blood-lang/blood) 0.0.28. It ships a native menu-bar tray app and
desktop window (Connections, Editor, Logs, Nodes, Settings), plus the `singswitch` CLI that the
app drives as its worker.

## Highlights

- **Small, lean footprint:** `12` lockfile dependencies, `~1.6 MB` CLI binary, `~2.6 MB` GUI
  binary, `86 MB` signed `.app` bundle (of which `80 MB` is the bundled `sing-box` binary).
- **Native macOS tray & chrome:** `NSStatusItem` + `NSMenu` with a Core Animation keyframe
  spinner behind a tiny C ABI (`singswitch.mac`), Dock visibility toggling, login item support,
  unified toolbar with centered traffic lights, and FSEvents watching with 150 ms debounce.
- **Hardened privilege & network boundaries:** scoped sudoers rules for launchd control, atomic
  symlink swap with automatic rollback, `/usr/bin/curl` (system trust store) for HTTP/TLS,
  `/usr/bin/shasum -a 256` for update verification, and safe quoting across `osascript` admin
  prompts.
- **Clean typography & themes:** Studio Feixen Standard (when locally staged) or bundled Geist
  with Geist Mono, Lucide vector icons, and Aster / Slate / Ember palettes in light and dark
  modes.

## System layout

SingSwitch manages:

- Profiles: `/usr/local/etc/sing-box/profiles`
- Active config symlink: `/usr/local/etc/sing-box/config.json`
- Logs: `/var/log/sing-box` (`error.log`, `access.log`)
- Managed binary: `/usr/local/libexec/singswitch/sing-box`
- LaunchDaemon: `app.lexiflix.singswitch-daemon`

## Requirements

- macOS 13 or later (Apple silicon for the bundled `sing-box` release).
- Blood 0.0.28 on `PATH` (pinned in `workspace.blood`).
- `curl`, `shasum`, `codesign` from macOS; `make` and bash for the build scripts.

Windows support is out of scope; this app targets macOS only.

## Build and run

```sh
make check          # blood check + lint over the workspace
make build          # target/singswitch and target/singswitch-app (release)
make snap           # render the main views to target/snaps/*.png
make bundle         # dist/SingSwitch.app (binaries, fonts, pinned sing-box, ad-hoc signed)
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
| `pkg/singswitch/mac` | `singswitch.mac` | Native AppKit glue behind a C ABI: `NSStatusItem` tray, Dock policy, login item, FSEvents watcher |
| `apps/singswitch` | `singswitch-cli` | `singswitch` CLI and JSON worker |
| `apps/singswitch-app` | `singswitch-app` | `ui.app.Runner` GUI and tray |

## Docs

- `docs/architecture.md` — process model, core API, security boundaries, and the macOS-native tray.
- `docs/cli-json.md` — the public `--json` contract and app-driven commands.
- `AGENTS.md` — engineering rules and Blood pitfalls for this repository.

## License

MIT. The icon and font licenses are in `assets/`.
