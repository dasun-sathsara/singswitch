# SingSwitch (Blood) engineering standards

This file binds every change to this repository, by a human or an agent. Read
`docs/architecture.md` before touching more than one package.

## Toolchain

- Blood is pinned in `workspace.blood` (`toolchain`). Install it with the official installer;
  `blood` switches to the pinned version on its own.
- `blood guide`, `blood guide std`, and `blood guide <topic>` are the language reference.
  `blood map --sig 'std.json.*'` prints exact signatures. Read them before guessing an API.
- The gate is `make check`: `blood check`, `blood lint`, and `blood test` over the whole
  workspace. It must pass before every commit.
- Build with `make build`; create the signed `.app` with `make bundle`; install with
  `make install` (see `README.md`).

## Hard rules

1. **`make check` passes on `main` at all times.** A red `main` is a bug in the last commit.
2. **The UI thread never blocks.** The app does no process, network, or slow disk work in
   `update` or `draw`. It starts a job (`apps/singswitch-app/jobs.blood`), which runs the CLI
   as a child process and reports back through a message. Reading a profile file is the only
   disk work allowed inline.
3. **Privileged paths are reviewed, not bypassed.** `pkg/singswitch/sudoers.blood`,
   `pkg/singswitch/elevation.blood`, `pkg/singswitch/service.blood` and `scripts/install-*`
   decide what root executes. A commit touching them says so in a `security:` trailer.
   Privileged binaries are fixed absolute paths, never looked up on `PATH`.
4. **Untrusted input fails, it never traps.** Profile names, profile JSON, daemon output,
   HTTP bodies, share links, and environment variables are parsed into `fails { Error }`.
   Index only after a bounds check; slice `str` only on a checked char boundary.
5. **Preserve the document.** Profile edits go through `singswitch.json` on a
   `std.json.Value`, which keeps key order and number text. Never round-trip a profile through
   a typed struct; that drops keys the user wrote.
6. **The CLI JSON contract is public.** `docs/cli-json.md` is the schema. Adding a field is
   fine; changing a field's meaning or type bumps `schema`.
7. **No new dependencies without a reason in the commit body.** Prefer `std`, then a
   first-party Blood package, then a fixed system binary (`/usr/bin/curl`, `/usr/bin/shasum`).

## Errors

- One error type: `singswitch.Error` (`pkg/singswitch/error.blood`). It carries an `ExitCode`,
  a message, hints, a cause, and a `Kind`. Extend `Kind` when a caller must branch; don't add
  new error types.
- A message says what failed; a hint says what to do next. Both are shown to people.
- Never swallow a failure silently. `catch { _ => {} }` is allowed only for best-effort cleanup
  (removing a temp file), with the reason obvious from context or stated in a comment.

## Code organization

- `pkg/singswitch` (namespace `singswitch`, sub-namespaces per module) is headless. It never
  depends on `ui` or `singswitch.mac`.
- `pkg/singswitch/mac` (namespace `singswitch.mac`) is the only place that talks to AppKit:
  tray, Dock policy, login item. The Objective-C lives in `pkg/singswitch/mac/native/`.
- `apps/singswitch` is the CLI; `apps/singswitch-app` is the GUI.
- Host access goes through services (`std.sys.Fs`, `std.sys.Process`, `singswitch.SingBox`,
  `singswitch.service.Daemon`), so tests swap in a layer instead of a mock seam.
- One responsibility per file. Keep functions short enough to read in one screen.

## Style

- Follow `blood guide style` and `blood guide naming`. Mark exports `pub`, helpers `priv`.
- Comments say why. Git history says what changed.
- Units go in names or types: `timeout_ns`, `delay_ms`, `std.time.Duration`.
- Tests sit in a sibling `*_tests.blood`. Test behavior through public functions with
  `std.sys.MemFs`, `std.r#test.TempDir`, and fake service layers.

## Blood pitfalls seen in this codebase

- `match` can't mutate what it inspects. Take the value out with `std.mem.replace`, `match move`,
  and put one back in every arm (see `singswitch.json.set`).
- A `for` element is a borrow. Return or store `x.clone()`, not `x`.
- Linear values (`std.sys.IoChild`, `std.os.Fd`) can't live in UI state. The app keeps child
  processes in `jobs.blood`, outside the `Runner` state.
- `dbg(x)` returns `x`; write `let _ = dbg(x)` in a statement position.

## Commits

- Subject: imperative, lowercase, no period. Body: why the change exists.
- One concern per commit. Committing to `main` is fine; never mix unrelated changes.

## UI rules

- No hover tooltips in the window; the tray tooltip is the one exception.
- No success banners. Success shows in the state it changes. Errors and warnings use the
  notice strip.
- Desktop notifications only for failures the user can't see while the window is hidden.
- Verify UI changes by rendering them (`make snap`) and looking at the image.
