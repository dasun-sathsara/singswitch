# Architecture

SingSwitch guards a sing-box profile switch on macOS. It validates the profile, swaps the
active config atomically, restarts the launchd daemon through four scoped sudo rules, and rolls
back to the previous profile if the daemon dies inside the health window. Everything else
(editor, logs, probes, remote profiles, updates, tray) is built around that switch.

The system layout is the one the Rust SingSwitch installs, so the two are interchangeable on one
machine: daemon label `app.lexiflix.singswitch-daemon`, profiles in
`/usr/local/etc/sing-box/profiles`, active config symlink `/usr/local/etc/sing-box/config.json`,
logs in `/var/log/sing-box`, managed binary `/usr/local/libexec/singswitch/sing-box`.

## Packages

| Path | Package | Namespace | Role |
| --- | --- | --- | --- |
| `pkg/singswitch` | `singswitch` | `singswitch`, `singswitch.*` | Headless core |
| `pkg/singswitch/mac` | `singswitch.mac` | `singswitch.mac` | AppKit glue: tray, Dock, login item |
| `apps/singswitch` | `singswitch-cli` | `singswitch_cli` | CLI, also the app's worker |
| `apps/singswitch-app` | `singswitch-app` | `singswitch_app` | GUI and tray |

Dependency direction: `singswitch-cli -> singswitch`, `singswitch-app -> singswitch, singswitch.mac, ui`.
The core never imports UI or AppKit.

## Process model

The app's main thread runs `ui.app.Runner`, which pumps AppKit. It never blocks.

- **Jobs.** Anything that runs a process or touches the network is a job: the app spawns the
  bundled CLI (`Contents/MacOS/singswitch --json <command>`) with `std.sys.spawn_io`, keeps the
  linear `IoChild` in `jobs.blood` outside the UI state, and polls it from the main loop while
  any job is live (a 30 ms `Shell.every` timer keeps the loop awake only then). When a job
  exits, its JSON document becomes a `Msg` delivered with `Runner.send`. Streaming jobs (latency
  probes, `logs --follow`) emit JSON Lines and deliver one message per line.
- **Why the CLI.** One implementation of every operation, one JSON contract
  (`docs/cli-json.md`) that both scripts and the app read, crash isolation, and no shared
  mutable state across threads. The CLI's exit code and JSON error body carry the same
  `singswitch.Error` the app shows.
- **Inline work.** Reading and parsing profile files, the form model, readiness, and clipboard
  writes happen inline: they are bounded local reads/OS calls. Log tails, validation, public IP
  lookups, and saves are jobs.
- **Tray.** `singswitch.mac` owns an `NSStatusItem` and its `NSMenu`. The app pushes a menu
  model and a visual state; the native side owns drawing and animation (a Core Animation
  keyframe track, so a busy main thread cannot stutter it). Clicks land in a native queue and a
  self-pipe whose read end the app registers with `Shell.fd`, so a click wakes the loop
  without polling.

## App modules (`apps/singswitch-app`)

| File | Contents |
| --- | --- |
| `main.blood` | `ui.app.Runner` entry, window/tray shell, job pump, effects (profile read, clipboard), tray sync |
| `state.blood`, `msg.blood` | One state value and a pure `update(mut State, Msg)` |
| `ops.blood` | Job orchestration: refresh, switch, sync, probes, update, logs, editor, IP |
| `jobs.blood` | Child-process runner outside UI state; streams final documents, progress phases, and JSON Lines |
| `doc.blood` | Typed readers for every CLI document |
| `view.blood`, `connections.blood`, `editor.blood`, `logs.blood`, `nodes.blood`, `settings_view.blood` | Views |
| `widgets.blood`, `theme.blood` | Aster/Slate/Ember themes, Geist faces, shared controls |
| `tray.blood` | Tray menu/tooltip model pushed to `singswitch.mac` |
| `settings.blood` | Reads and writes the Rust app's `ui-settings.json` schema |
| `snap.blood`, `fixtures.blood` | Headless PNG snapshots and test fixtures |

The Editor has a guided form over `singswitch.form.Model` and a JSON tab; the Logs view follows the
CLI's JSON Lines stream and keeps 5,000 records per stream; the Nodes view switches selector
members over the Clash API; the Connections view shows the public egress IP and restarts the
live profile; window size is saved on close. macOS shortcuts: Cmd-1..5 switch tabs, Cmd-N/I add
profiles, Cmd-E edits, Cmd-Backspace deletes, Cmd-S/Cmd-Shift-S save, Cmd-R refreshes the IP,
Cmd-Shift-K toggles the service, Cmd-, opens Settings, and Escape backs out of a dialog or
returns to Connections.

## Core modules (`pkg/singswitch`)

| File | Namespace | Port of | Contents |
| --- | --- | --- | --- |
| `error.blood` | `singswitch` | `error.rs` | `Error`, `ExitCode`, `Kind`, text helpers |
| `layout.blood` | `singswitch` | `layout.rs` | `Layout`, binary resolution |
| `json.blood` | `singswitch.json` | (serde_json use) | order-preserving `Value` edits |
| `fmt.blood` | `singswitch.fmt` | (Rust `{:?}`) | debug quoting for messages |
| `singbox.blood` | `singswitch` | `checker.rs` (trait) | `SingBox` service, `TempFile`, `check_temp_bytes` |
| `check.blood` | `singswitch.check` | `checker.rs` | `SingBox.Exec`, latency and speed probes |
| `exec.blood` | `singswitch.exec` | `runner.rs` | bounded process runs, sudo wrapper |
| `service.blood` | `singswitch.service` | `service/*.rs` | `RunState`, `Health`, `Daemon` service, launchd layer |
| `sudoers.blood` | `singswitch.sudoers` | `sudoers.rs` | the four rules, one table |
| `lock.blood` | `singswitch.lock` | `lock.rs` | store lock |
| `logs.blood` | `singswitch.logs` | `logs.rs` | classify, tail, follow with rotation detection |
| `net.blood` | `singswitch.net` | `net.rs` + `ureq` | HTTP through `/usr/bin/curl` |
| `ip.blood` | `singswitch.ip` | `ip.rs` | public IP lookup |
| `update.blood` | `singswitch.update` | `updater.rs` | release lookup, SHA-256 verify, extract, install |
| `elevation.blood` | `singswitch.elevation` | `elevation.rs` | administrator prompt via `osascript` |
| `notify.blood` | `singswitch.notify` | `notify.rs` | CLI-side notifications |
| `remote.blood` | `singswitch.remote` | `remote.rs` | remote profile fetch and validate |
| `clash.blood` | `singswitch.clash` | `clash_groups.rs` | selector groups over the Clash API |
| `readiness.blood` | `singswitch.readiness` | `readiness.rs` | which required fields are empty |
| `form.blood` | `singswitch.form` | `form_model.rs` | guided-editor model over the JSON |
| `profile.blood` | `singswitch.profile` | `profile.rs` | names, store listing, active profile |
| `source.blood` | `singswitch.source` | `source.rs` | remote-source sidecars |
| `activate.blood` | `singswitch.activate` | `activator.rs` | atomic symlink swap and rollback |
| `link.blood` | `singswitch.link` | `profile_link.rs` | share-link import |
| `doctor.blood` | `singswitch.doctor` | `doctor.rs` | installation diagnostics |
| `controller.blood` | `singswitch.controller` | `controller.rs` | the operations the CLI exposes |

Windows support (`winsw.rs`, `win_rpc.rs`, the named-pipe agent) is not ported. Blood's
Windows UI is experimental and has no tray; this port is macOS only.

## Security choices that differ from the Rust app

- **TLS and hashing use the OS.** Blood's TLS and crypto are pre-alpha and unaudited, so
  `singswitch.net` runs `/usr/bin/curl` (system trust store, which also honours corporate CAs)
  and `singswitch.update` verifies with `/usr/bin/shasum -a 256`. Both are fixed absolute paths.
- Everything else in `SECURITY.md` carries over unchanged.

## Testing

`blood test` runs everything. Core tests provide `std.sys.MemFs` or a `TempDir`, plus fake
layers for `SingBox` and `Daemon`, and assert on the public functions. App tests drive `draw`
and `update` headlessly with `ui.FakeShell`. `make snap` renders the main screens to PNG.

## Core API (system modules)

Entry points the CLI and the controller call. Every one fails `singswitch.Error` unless noted.

- **`singswitch.exec`**: `run(program, args, timeout_ns) -> Outcome`, `run_bounded` (fails on
  timeout with the child's last output), `run_with(program, args, Options { stdin, timeout_ns,
  max_capture_bytes, raw_stdout })`, `sudo(program, args, timeout_ns)` (`/usr/bin/sudo -n`; a
  refusal fails `Error.sudo_not_configured`), `Outcome.combined()`, `Outcome.or_timeout(err)`.
  A missing program fails with `Kind.ProgramMissing`; a nonzero exit or timeout is an `Outcome`.
- **`singswitch.service`**: `RunState`, `Health` (`crashed_since`), `parse_launchd_print`,
  `is_sudo_refusal`, and `service Daemon { restart, stop, probe }`. Layers:
  `Daemon.Launchd(layout)` for the host; `Daemon.Memory` for tests, scripted with
  `Daemon.Memory.push_health`, `push_probe_error`, `fail_next_restart`, `fail_next_stop`,
  `set_live`, and inspected with `calls()` and `count(call)`. An unscripted memory daemon acts
  healthy: running with a fresh pid after each restart, stopped after a stop.
- **`singswitch.sudoers`**: `Rule` (`Print`, `Kickstart`, `Bootout`, `Bootstrap`), `RULES`,
  `argv(layout, rule)`, `render(layout, user)` (the sudoers file), `validate_user(user)`.
- **`singswitch.lock`**: `acquire(layout, timeout_ns) -> StoreLock` (linear; `defer
  lock.release()`), `acquire_path`, `busy()`. A timeout fails with `Kind.Busy`.
- **`singswitch.logs`**: `classify(line) -> LogLevel`, `contains_ignore_ascii_case`,
  `read_tail_lines(path, max_lines) -> Tail`, `read_appended_lines(path, offset) -> Appended`,
  `Follower { path, offset, id }.poll()` (rotation via dev, inode, and a head fingerprint),
  `file_id`, `append_bounded`, `LogCounts.sync`. Readers fail `std.sys.IoError` so a follower
  can skip a briefly missing file.
- **`singswitch.net`**: `get(url, GetOptions) -> Response`, `request(method, url, body, headers,
  options)`, `Response.is_success()`, `Response.text()`, `wrap(err, context)`. Transport
  failures carry `Kind.Network`, oversize bodies `Kind.TooLarge`; any HTTP status is a
  `Response`.
- **`singswitch.ip`**: `fetch_ip_info(url) -> Info`, `parse_ip_info`, `Info.formatted_location()`.
- **`singswitch.update`**: `check_latest(current) -> Option<BinaryUpdate>`, `stage(update) ->
  Staged` (download, verify, extract, version check), `verify_archive(archive, sha256)` (re-check
  before the install), `Staged.remove()`; pieces: `select_update`, `sha256_file`,
  `extract_archive`, `verify_executable`.
- **`singswitch.elevation`**: `shell_quote`, `applescript_literal`, `run_admin(script,
  timeout_ns)`, `is_cancelled(outcome)`, `singbox_install_script(layout, staged, was_running)`,
  `install_singbox(layout, staged, was_running)`.
- **`singswitch.notify`**: `service Notifier { notify_error, notify_info }` with
  `Notifier.AppleScript` and `Notifier.Silent`; `applescript_safe`.
- **`singswitch.check`**: layer `singswitch.SingBox.Exec(bin)`, `parse_version`,
  `neutralise_side_effects`, `probe_latency_bytes(bin, config, tag, url) -> u64` (ns),
  `probe_download_speed_bytes(bin, config, tag, url, bytes) -> SpeedMeasurement`.
- **`singswitch.remote`**: `normalise_profile_url`, `fetch_remote_profile(url) -> Vec<u8>`,
  `validate_remote_body(body)` (needs `SingBox`).
- **`singswitch.clash`**: `Endpoint.from_config`, `find_groups`, `read_config`,
  `active_groups_from_disk`, `fetch_groups(controller, secret)`, `merge_live`,
  `select_group_member(controller, secret, group, member)`, `api_url`.
- **`singswitch.fmt`**: `debug_str`, `debug_char` (Rust `{:?}` quoting for messages).

## Core API (profile modules)

All failures are `singswitch.Error` unless noted. Paths are strings; `l` is a `singswitch.Layout`.

- `singswitch.readiness`: `Field` (`.key()` is the `--set` name, `.label()` the human one),
  `is_set(value)`, `required(outbound_type)`, `required_tls(model)`, `labels(fields)` (the input
  of `Error.profile_incomplete`), `join_labels(fields)`, `tun_advisory(model) -> Option<str>`.
- `singswitch.form`: `Model` (field defaults describe a new profile), `Model.from_json_str`,
  `Model.from_value`, `Model.missing()`, `Model.set_field(key, value)`,
  `Model.apply_to_value(mut root) -> Vec<str>` (skipped sections), `Model.apply_to_json_str(raw)
  -> Applied { text, skipped }`, `apply_set(name, content, pairs)` (what `edit --set` writes),
  `is_managed_outbound`, `tun_index`, `outbound_index`.
- `singswitch.profile`: `validate_name`, `is_valid_name`, `path_for`, `name_for`, `Profile`
  (`.ready()`), `ConfigFacts` (`.tun_state()`), `extract_config_facts`, `list(profiles_dir)`
  (sorted, ghosts skipped), `find(profiles, name)`, `read`, `write` (atomic), `create`
  (exclusive), `create_from_skeleton`, `skeleton()`, `active_path(l)`, `active_name(l)` (only a
  link to `<profiles_dir>/<valid>.json` names a profile), `is_profile_path`, `quote`.
- `singswitch.source`: `path_for`, `read`, `write`, `remove`, `sourced(profiles_dir) -> Sourced {
  names, unreadable }`.
- `singswitch.activate`: `activate(l, target) -> Rollback` (refuses targets outside the store or
  linking out of it), `Rollback.rollback()`, `.known()`, `.description()`, `check_target`,
  `clear(l)`, `swap_link(link, target)`, `write_file_atomic(path, bytes, mode)`,
  `write_new_file_exclusive(path, bytes, mode)` (fails `std.sys.IoError` so callers see `Exists`).
- `singswitch.link`: `import(profiles_dir, name, link)` (needs `singswitch.SingBox`),
  `profile_from_link(link)`, `outbound_from_link(link)`, `decode_base64`, `percent_decode`.
