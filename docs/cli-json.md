# JSON output

Every command accepts `--json` and prints exactly one JSON document to stdout. Errors go to the
same stream in the same shape, so a caller parses one format:

```json
{"schema": 1, "code": 2, "error": "profile needs a server", "hints": ["singswitch edit home"]}
```

`schema` is `1`. It changes only when an existing field changes meaning or type, and the release
notes say which. New fields do not bump it, so read the fields you need and ignore the rest.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success. |
| 1 | General: usage, missing profile, I/O, network. |
| 2 | Validation: `sing-box check` rejected the profile, or required fields are empty. |
| 3 | Service failure: the daemon would not start or died during the verification window. |
| 4 | Missing privileges: the sudo rule or elevation prompt was declined. |

The code is repeated in the JSON body, so a caller that loses the exit status still sees it.

## Prompts

No command prompts when stdin is not a terminal. `add` and `edit` open `$EDITOR` only when stdin
is a terminal and neither `--from` nor `--set` was given. A script can call them without passing
a flag to suppress the editor.

## Readiness

`list` and `status` report `ready` plus a `missing` list naming the fields still to fill. That
separates "not configured yet" from "configured wrongly": the first has empty fields, the second
fails `sing-box check`.

## Following logs

`logs --json --follow` writes JSON Lines, one object per line, flushed as it goes. When the log
rotates or truncates mid-stream it emits a marker line:

```json
{"gap": "log rotated or truncated"}
```

The marker separates a quiet service from a lost tail.

## `--set`

`--set key=value` rejects an unknown key, an out-of-range port, and a malformed value before
anything is written. It also refuses a value with nowhere to go: setting `tun_mtu` on a config
without a tunnel is an error naming the missing section, not a silent no-op.

Values are written only into sections the document already has. A one-field edit never adds a
`log` section or a tag to an untagged outbound, because rewriting a working config loses custom
DNS or routing rules.

## Commands the app drives

The app runs every blocking operation as `singswitch --json <command>` and reads the same
documents scripts do. These commands exist for it, and scripts may use them too.

### `use <name> --progress`

With `--json`, writes one JSON Lines event per activation phase before the final document:

```json
{"phase": "validating"}
{"phase": "updating_config"}
{"phase": "restarting_service"}
{"phase": "verifying_health"}
{"phase": "rolling_back"}
{"schema": 1, "profile": "home", "state": "running"}
```

`rolling_back` appears only when the daemon failed the health window. The last line is the
normal `use` document or the error document.

### `edit <name> --from - --allow-invalid`

Saves the document read from stdin even when `sing-box check` rejects it, and reports
`"valid": false` with the checker's message instead of failing. Without `--allow-invalid` a
rejected document is not written and the command exits 2.

### `import <name> <link>`

Creates a profile from a share link (`vless://`, `vmess://`, `trojan://`, `ss://`,
`hysteria2://`): `{"schema": 1, "profile": "home", "path": "..."}`.

### `probe <name> [--from PATH|-] [--url URL] [--speed [--bytes N]]`

Measures the profile's main outbound without activating it, through `sing-box tools fetch` on
an inert temporary copy. `--from` measures an unsaved document instead of the file.

```json
{"schema": 1, "profile": "home", "outbound": "proxy", "latency_ms": 182.4}
{"schema": 1, "profile": "home", "outbound": "proxy", "bytes": 10485760, "elapsed_ms": 2210.0, "mbps": 37.96}
```

### `groups`

Selector and URL-test groups of the active profile, merged with the live Clash API state when
the daemon runs and the profile enables `experimental.clash_api`:

```json
{"schema": 1, "profile": "home", "running": true, "live": true, "error": null,
 "groups": [{"tag": "proxy", "kind": "selector", "selected": "hk-1", "members": ["hk-1", "sg-1"]}]}
```

`error` explains why live state is missing (API disabled, unreachable, refused).

### `select <group> <member>`

Switches a selector group through the Clash API: `{"schema": 1, "group": "proxy", "selected": "sg-1"}`.

### `update check` and `update apply`

`check` compares the managed sing-box with the latest stable release:
`{"schema": 1, "current": "1.12.4", "latest": "1.12.5", "available": true}`.
`apply` downloads, verifies the SHA-256 digest, stages, asks for administrator approval,
installs, and restarts the daemon if it was running: `{"schema": 1, "installed": "1.12.5", "restarted": true}`.
A declined prompt exits 4.

### `doctor`

Installation diagnostics: `{"schema": 1, "ok": false, "checks": [{"name": "sudoers", "ok": false, "detail": "...", "hint": "..."}]}`.
