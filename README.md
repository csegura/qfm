# qfm

A small, fast terminal file manager written in Rust. Type to filter, look at the preview, press
Enter. When you leave, your shell can follow you to the folder you were in.

![qfm with a filtered file list, a marked file and a preview](docs/screenshot.svg)

## Features

- **Fuzzy filter** as you type.
- **Preview** of text files with syntax highlighting, folders with their colors, and images.
- **Recursive lists** of all files or all folders, and **search inside files** with `rg`.
- **Git marks** and the current branch.
- **Create, rename, copy, move and trash** files. Nothing is ever replaced or deleted for good.
- **Mark several items** and work on them together.
- **Fix permissions** of files that came from Windows.
- **Jump** to the folders that zoxide knows.
- **Colors** from your `LS_COLORS`.
- Sort by name, size or date, show or hide hidden files, and add up the size of a folder.
- The list follows changes on disk. Sort, view and cursor positions stay between sessions.
- Open in your editor, in VS Code or in the default application. Copy paths. See `stat`.
- **`cd` on exit** through a small shell function.

## Requirements

Linux or WSL, and a recent Rust toolchain (tested with 1.99).

qfm runs without the programs below, but the matching feature needs them:

| Program | Used for |
|---|---|
| `git` | git marks and branch |
| `rg` (ripgrep) | search inside files |
| `batcat` or `bat` | syntax highlighting (without it, plain text) |
| `zoxide` | Alt+Z |
| `code` | Alt+C |
| `explorer.exe` and `wslpath` (WSL), or `xdg-open` | Ctrl+O |
| `clip.exe` (WSL), `wl-copy` or `xclip` | copy path |

## Install

### Debian package (amd64 and arm64)

The package holds a static binary, so it does not depend on the glibc version.

```sh
deb=qfm_0.2.1_$(dpkg --print-architecture).deb
base=https://github.com/csegura/qfm/releases/download/v0.2.1
curl -fL -O $base/$deb -O $base/$deb.sha256
sha256sum -c $deb.sha256
sudo apt install ./$deb
echo '. /usr/share/qfm/qfm.sh' >> ~/.zshrc    # or ~/.bashrc: adds the `fm` function
```

### From source

```sh
git clone https://github.com/csegura/qfm.git
cd qfm
make install     # builds and copies qfm to ~/.local/bin
```

Make sure that `~/.local/bin` is in your `PATH`.

## Shell integration

A program cannot change the folder of your shell. With `--cwd-file`, Ctrl+X writes the current
folder to a file, and this function (zsh or bash) reads it:

```sh
fm() {
    local cwd_file code
    cwd_file="$(mktemp)" || return
    qfm --cwd-file "$cwd_file" "$@" < /dev/tty
    code=$?
    [[ -s "$cwd_file" ]] && cd -- "$(<"$cwd_file")"
    command rm -f -- "$cwd_file"
    return $code
}
```

To open it with Ctrl+E in zsh:

```sh
fm-widget() { fm; zle reset-prompt }
zle -N fm-widget
bindkey '^E' fm-widget   # after `bindkey -v` or `bindkey -e`, if you use one
```

You can also run it directly:

```sh
qfm [DIR] [--cwd-file PATH]
```

## Keys

Press `?` inside qfm to see them. You can [change them](#change-the-keys).

| Key | Action |
|---|---|
| `?` with an empty filter, Alt+K, F1 | show the keys (some terminals keep F1) |
| **Move** | |
| Up, Down, PageUp, PageDown, Home, End | move the cursor |
| Enter, Right | open the folder, or [view](#viewers) or edit the file |
| Left, Backspace with an empty filter | parent folder |
| Alt+Z | jump to a folder that zoxide knows |
| **Files** | |
| Ctrl+E | edit in `$EDITOR` (default `vim`) |
| Ctrl+O | open with the default application |
| Alt+C | open the current folder in VS Code |
| Ctrl+Y, Alt+Y | copy the path, or the Windows path (WSL) |
| Alt+I | show `stat` of the selected item |
| Alt+S | add up the size of the folder |
| Tab, Insert | mark or unmark an item, and go to the next one |
| Ctrl+A | mark or unmark all rows that the filter shows |
| **Change files** (the marked items, or the one under the cursor) | |
| Ctrl+N | new file, or new folder when the name ends with `/` |
| F2, Alt+R | rename |
| Alt+W, Alt+X | take the items to copy, or to move |
| Alt+V | put the taken items in the current folder |
| Delete | move to the trash, after a question |
| Alt+M | fix permissions, after a question |
| **Find** | |
| letters | filter the list |
| Ctrl+D, Ctrl+F | list all folders, or all files, below the current folder |
| Ctrl+G | search inside files (2 or more characters, `rg` regular expression) |
| **View** | |
| Alt+P | show or hide the preview |
| Shift+Up, Shift+Down (or with Alt) | scroll the preview. Windows Terminal and tmux often use Alt with the arrows for panes |
| Alt+H | hidden files: all but `.git`, none, all |
| Ctrl+S | sort by name, size or date |
| **Leave** | |
| Esc | cancel the running task; close the help, information, list or search; clear the marks, the filter or the taken items; then quit |
| Ctrl+X | quit and `cd` to the current folder |
| Ctrl+Q, Ctrl+C | quit |

Git marks: `M` modified, `A` added, `D` deleted, `?` untracked, `U` conflict.

## Select files

Press Tab on each file that you want. A dot and a yellow name show the marks, and the bottom bar
counts them. To select many, type a filter and press Ctrl+A. Copy, move, trash, permissions, copy
path and folder size then work on all marked items. Esc removes the marks.

The filter is fuzzy: `.log` also finds `notes.long-page.txt`. End it with `$` to match the end of the
name, as in `.log$`. Marks stay when you change the filter, and the bar says how many are not shown.

Without marks, these actions work on the item under the cursor.

## Change the keys

```sh
mkdir -p ~/.config/qfm
qfm --print-keys > ~/.config/qfm/keys.conf    # replaces an older file
```

If you set `XDG_CONFIG_HOME`, the file is `qfm/keys.conf` in that folder.

The file lists every action with its default keys as comments. Remove the `#` of a line to change it:

```text
sort = f5
rename = f2, ctrl+r
trash = none
```

- A line replaces all keys of its action. A key that you give to an action is taken from the default
  that had it.
- Letters need `ctrl+` or `alt+`, because plain letters filter the list. Enter, Esc, Backspace and `?`
  cannot be changed.
- qfm refuses keys that terminals cannot send or send as another key, such as `ctrl+1` or `ctrl+tab`.
- A wrong line changes nothing, and qfm shows it when it starts. The help shows your keys.
- Some keys never reach qfm, because the terminal or tmux uses them.

## Viewers

Add `view` lines to the same `keys.conf` to open some kinds of files in other programs:

```text
view csv tsv xlsx docx = qv
view db sqlite sqlite3 = qsql
```

- Enter or Right opens such a file in the program. Ctrl+E still opens the editor, and a content
  search result opens the editor at its line.
- The extension can be in upper or lower case. The file is added after the last argument. No shell
  reads the line, so quotes and `~` do not work.
- The program must use the terminal until you close it. qfm then comes back.
- `qfm --print-keys` has these two lines as comments. Nothing is registered until you add a line.

## Change files

- Nothing is replaced. A copy whose name exists becomes `name (2).txt`. A move or a rename stops
  with a message.
- A copy gets its name only when it is complete. When you cancel it or it fails, the part is removed.
- A move to another drive copies first. When the copy is in place, the original goes to the trash, so
  empty that trash to free the space.
- A copy keeps permissions, dates and links. It does not keep the owner, ACLs, extended attributes
  or hard links between files.
- Delete uses the trash of the drive: `~/.local/share/Trash` for your home drive, or `.Trash-UID` at
  the top of another drive, such as `/mnt/c`. This is not the Windows Recycle Bin. When a drive
  cannot have a trash, qfm says so and deletes nothing.
- To get an item back, move it out of the `files` folder of the trash, or use `gio trash --restore`.

## Fix permissions

Alt+M works on the marked items, or on the item under the cursor, with everything inside them.
It shows what would change and waits for `y`.

- It only removes permissions and never adds one. Folders, scripts that start with `#!` and Linux
  programs are limited to `755`, other files to `644`. So `777` becomes `755` or `644`, and `600`
  or `640` stay as they are.
- Links, hard-linked files and the content of `.git` folders are not touched.
- An item that changed after it was shown is reported and left alone.
- On a Windows drive, `chmod` needs the `metadata` mount option (`[automount]` in `/etc/wsl.conf`).

## Preview

The preview is on the right when the terminal is at least 80 columns wide.

- Folders show their first 500 names, with the colors of `LS_COLORS`.
- Images (PNG, JPEG, GIF, BMP, WebP, TIFF, ICO) use the Sixel, Kitty or iTerm2 protocol when the
  terminal reports one. Otherwise they are drawn with block characters, at low resolution.
- On narrower terminals, Alt+I still shows the file information below the list.

Sizes get warmer colors from bytes to gigabytes. Dates are brighter for today, this week and this
month. In a narrow list the date gets shorter and then goes away. Folders have no size.

## Behavior to know

- The list looks for changes every 2 seconds, less often in slow folders. Git marks follow when a
  file in the folder changes, not after a commit in another window.
- The settings are in `~/.local/state/qfm/state`, with the cursor position of the last 500 folders.
- Content search follows ignore files (`.gitignore` and your global ignore file), so it skips
  ignored files. The recursive lists include them.
- Previews stop at 500 lines, recursive lists at 50,000 items and searches at 2,000 matches.
  The screen says so.
- A search result opens the editor with `+LINE`. `vim`, `nvim`, `nano` and `emacs` accept it.
- Ctrl+O on a program or script can run it, as a double click does.
- Explorer cannot open a name that has a comma.

## Development

```sh
make test        # unit tests
make test-tui    # drives the release binary in a terminal (needs Python with pexpect and pyte)
make lint        # formatting and clippy, warnings are errors
make deb         # Debian package; needs `rustup target add $(uname -m)-unknown-linux-musl`
```

Builds go to `~/.cache/cargo-target/qfm`; set `CARGO_TARGET_DIR` to change that.

| File | Role |
|---|---|
| `app.rs` | state and actions |
| `keys.rs`, `help.rs` | key bindings and their popup |
| `viewers.rs` | programs for some kinds of files |
| `ui.rs`, `footer.rs` | drawing |
| `listing.rs`, `filter.rs` | folders, recursive walk, fuzzy match |
| `preview.rs`, `picture.rs` | text, folder and image previews |
| `git.rs`, `search.rs` | git status and `rg` |
| `worker.rs` | background threads |
| `external.rs`, `desktop.rs` | editor, default application, VS Code, clipboard |
| `app/files.rs`, `ops.rs`, `trash.rs` | file operations |
| `perms.rs`, `confirm.rs` | permission fix and the questions |
| `dirs.rs` | configuration, state and data folders |
| `measure.rs`, `jump.rs`, `state.rs` | folder sizes, zoxide, saved settings |
| `theme.rs` | fixed colors |
| `colors.rs`, `text.rs` | `LS_COLORS`, text width and formats |
| `hangup.rs` | ends the process when the terminal closes |

To release: raise the version in `Cargo.toml` and in this file, commit, and push a tag such as
`v0.2.0`. GitHub Actions tests the packages for amd64 and arm64 and publishes them.

Built with [ratatui](https://ratatui.rs),
[ratatui-image](https://github.com/ratatui/ratatui-image),
[nucleo](https://github.com/helix-editor/nucleo) and
[lscolors](https://github.com/sharkdp/lscolors).

## License

[MIT](LICENSE)
