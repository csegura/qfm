# qfm

Terminal file manager in Rust (ratatui). It replaces the fzf-based `fm` function in `~/.dotfiles/zsh/zfunctions.zsh`.

## Commands

- `make test` - unit tests
- `make test-tui` - drives the release binary in a PTY (needs Python `pexpect` and `pyte`)
- `make lint` - `cargo fmt --check` and clippy with warnings as errors
- `make deb` - Debian package; `make screenshot` - `docs/screenshot.svg`
- `make install` - copies the release binary to `~/.local/bin`

The Makefile sets `CARGO_TARGET_DIR` under `~/.cache`, because builds on `/mnt/e` are slow.

## Structure

- `app.rs` holds the state. `keys.rs` has the table of actions with their default keys, and reads the user's `~/.config/qfm/keys.conf`. `ui.rs` only draws.
- `footer.rs` draws the bottom bar, `help.rs` the key popup (a test fails when an action of `keys.rs` is missing). Messages must take key names from `app.keys.label`. `preview.rs` builds text and folder previews, `picture.rs` image previews.
- `viewers.rs` reads the `view` lines of `keys.conf`: the programs that open some kinds of files.
- `colors.rs` maps `LS_COLORS` to styles. `desktop.rs` opens files and copies paths. Tests must use stand-ins for `explorer.exe` and `clip.exe`.
- `worker.rs` runs previews, walks, git and `rg` on threads. Results carry a job id or a target, so stale results are dropped.
- `ops.rs` creates, renames, copies and moves; `trash.rs` deletes to the trash. `app/files.rs` asks and starts them. They must never replace an item or delete one for good.
- `state.rs` saves settings and cursor positions. Tests pass `State::default()` or their own `XDG_STATE_HOME`.
- `perms.rs` plans and applies the permission fix, `confirm.rs` asks first. It must never add a permission.
- `external.rs` runs the editor. Do not use `Terminal::clear`: it asks for the cursor position and can fail.
- `hangup.rs` ends the process when the terminal closes, because crossterm loops for ever.

## Release

Set the version in `Cargo.toml` and `README.md`, then push the tag `vX.Y.Z`. `.github/workflows/ci.yml` tests, packages (amd64, arm64) and publishes.

## Rules

- On-screen text is English.
- An error must reach the status line. It must not look like an empty list.
