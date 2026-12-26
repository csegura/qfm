# qfm

A small, fast terminal file manager written in Rust. Type to filter, look at the preview, press
Enter. When you leave, your shell can follow you to the folder you were in.

```text
 ~/demo/project                                                               sort: name | git: main
>   8
  .git/                                     12-26 08:26│   1 [package]
  assets/                                   12-26 08:26│   2 name = "demo"
  docs/                                     12-26 08:26│   3 version = "0.1.0"
  src/                                      12-26 08:26│
  Cargo.toml                           42 B 12-26 08:26│
  Makefile                             20 B 12-26 08:26│
M README.md                            31 B 12-26 08:26│
? todo.txt                              2 B 12-26 08:26│
 BROWSE  5/8   -rw-r--r--  42 B  2026-12-26 08:26  Cargo.toml                                ? help
```

## Features

- **Fuzzy filter** as you type.
- **Preview** of text files with syntax highlighting, folders with their colors, and images.
- **Recursive lists** of all files or all folders, and **search inside files** with `rg`.
- **Git marks** and the current branch.
- **Mark several items** to copy their paths, and **fix permissions** of files that came from Windows.
- **Colors** from your `LS_COLORS`.
- Sort by name, size or date, and show or hide hidden files.
- Open in your editor, in VS Code or in the default application. Copy paths. See `stat`.
- **`cd` on exit** through a small shell function.

qfm does not create, rename, move or delete files.

## Requirements

Linux or WSL, and a recent Rust toolchain (tested with 1.99).

qfm runs without the programs below, but the matching feature needs them:

| Program | Used for |
|---|---|
| `git` | git marks and branch |
| `rg` (ripgrep) | search inside files |
| `batcat` or `bat` | syntax highlighting (without it, plain text) |
| `code` | Alt+C |
| `explorer.exe` and `wslpath` (WSL), or `xdg-open` | Ctrl+O |
| `clip.exe` (WSL), `wl-copy` or `xclip` | copy path |

## Install

### Debian package (amd64)

The package holds a static binary, so it does not depend on the glibc version.

```sh
base=https://github.com/csegura/qfm/releases/download/v0.1.0
curl -fLO $base/qfm_0.1.0_amd64.deb -fLO $base/qfm_0.1.0_amd64.deb.sha256
sha256sum -c qfm_0.1.0_amd64.deb.sha256
sudo apt install ./qfm_0.1.0_amd64.deb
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

Press `?` inside qfm to see them.

| Key | Action |
|---|---|
| `?` with an empty filter, Alt+K, F1 | show the keys (some terminals keep F1) |
| **Move** | |
| Up, Down, PageUp, PageDown, Home, End | move the cursor |
| Enter, Right | open the folder, or edit the file |
| Left, Backspace with an empty filter | parent folder |
| **Files** | |
| Ctrl+E | edit in `$EDITOR` (default `vim`) |
| Ctrl+O | open with the default application |
| Alt+C | open the current folder in VS Code |
| Ctrl+Y, Alt+Y | copy the path, or the Windows path (WSL) |
| Alt+I | show `stat` of the selected item |
| Tab | mark or unmark an item (copy and permission fix use the marks) |
| Alt+M | fix permissions |
| **Find** | |
| letters | filter the list |
| Ctrl+D, Ctrl+F | list all folders, or all files, below the current folder |
| Ctrl+G | search inside files (2 or more characters, `rg` regular expression) |
| **View** | |
| Alt+P | show or hide the preview |
| Alt+Up, Alt+Down | scroll the preview |
| Alt+H | show or hide hidden files |
| Ctrl+S | sort by name, size or date |
| **Leave** | |
| Esc | close the help, information, list or search; clear the filter; then quit |
| Ctrl+X | quit and `cd` to the current folder |
| Ctrl+Q, Ctrl+C | quit |

Git marks: `M` modified, `A` added, `D` deleted, `?` untracked, `U` conflict.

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

- Folders are listed by `ls`, with the colors of `LS_COLORS`.
- Images (PNG, JPEG, GIF, BMP, WebP, TIFF, ICO) use the Sixel, Kitty or iTerm2 protocol when the
  terminal reports one. Otherwise they are drawn with block characters, at low resolution.
- On narrower terminals, Alt+I still shows the file information below the list.

In a narrow list the date gets shorter and then goes away. Folders have no size.

## Behavior to know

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
make deb         # Debian package; needs `rustup target add x86_64-unknown-linux-musl`
```

Builds go to `~/.cache/cargo-target/qfm`; set `CARGO_TARGET_DIR` to change that.

| File | Role |
|---|---|
| `app.rs` | state and actions |
| `keys.rs`, `help.rs` | key bindings and their popup |
| `ui.rs`, `footer.rs` | drawing |
| `listing.rs`, `filter.rs` | folders, recursive walk, fuzzy match |
| `preview.rs`, `picture.rs` | text, folder and image previews |
| `git.rs`, `search.rs` | git status and `rg` |
| `worker.rs` | background threads |
| `external.rs`, `desktop.rs` | editor, default application, VS Code, clipboard |
| `perms.rs`, `confirm.rs` | permission fix |
| `theme.rs` | fixed colors |
| `colors.rs`, `text.rs` | `LS_COLORS`, text width and formats |
| `hangup.rs` | ends the process when the terminal closes |

Built with [ratatui](https://ratatui.rs),
[ratatui-image](https://github.com/ratatui/ratatui-image),
[nucleo](https://github.com/helix-editor/nucleo) and
[lscolors](https://github.com/sharkdp/lscolors).
