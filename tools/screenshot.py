"""Draws an SVG of the real program on a demo folder. Usage: screenshot.py QFM OUTPUT"""

import os
import subprocess
import sys
import tempfile
import time
from html import escape
from pathlib import Path

import pexpect
import pyte

COLS, ROWS = 110, 22
CELL_W, CELL_H, PAD = 8.4, 18, 14
BACKGROUND, TEXT = "#1c1c1c", "#d0d0d0"
NAMED = {
    "black": "#1c1c1c", "red": "#d75f5f", "green": "#87af5f", "brown": "#d7af5f",
    "blue": "#5f87d7", "magenta": "#af87d7", "cyan": "#5fafaf", "white": "#d0d0d0",
    "brightblack": "#767676", "brightred": "#ff8787", "brightgreen": "#afd787",
    "brightbrown": "#ffd787", "brightblue": "#87afff", "brightmagenta": "#d7afff",
    "brightcyan": "#87d7d7", "brightwhite": "#ffffff",
}
LS_COLORS = "di=1;34:ln=36:ex=32:*.md=33:*.toml=35:*.png=35"


def demo(root):
    files = {
        "Cargo.toml": '[package]\nname = "demo"\nversion = "0.1.0"\n',
        "Makefile": "build:\n\tcargo build --release\n",
        "README.md": "# demo\n",
        "src/main.rs": 'mod store;\n\nfn main() {\n    let items = store::load("items.db");\n'
        "    for item in &items {\n        println!(\"{item}\");\n    }\n}\n",
        "src/store.rs": "pub fn load(path: &str) -> Vec<String> {\n    vec![path.to_owned()]\n}\n",
        "docs/guide.md": "# Guide\n",
        "assets/logo.txt": "logo\n",
    }
    for name, content in files.items():
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        (root / name).write_text(content)
    for name, size, days in (
        ("assets/slides.pdf", 2_400_000, 12), ("docs/notes.txt", 14_000, 3), ("assets/logo.txt", 5, 90),
    ):
        with open(root / name, "a") as file:
            file.truncate(size)
        old = time.time() - days * 24 * 60 * 60
        os.utime(root / name, (old, old))
    git = ["git", "-C", str(root), "-c", "user.name=demo", "-c", "user.email=demo@example.com"]
    subprocess.run([*git, "init", "-q", "-b", "main"], check=True)
    subprocess.run([*git, "add", "."], check=True)
    subprocess.run([*git, "commit", "-qm", "init"], check=True)
    (root / "README.md").write_text("# demo\n\nMore text.\n")
    (root / "src/todo.txt").write_text("- write tests\n")
    (root / "src/main.rs").write_text(files["src/main.rs"] + "\n// changed\n")


def capture(program, root, home):
    screen = pyte.Screen(COLS, ROWS)
    stream = pyte.ByteStream(screen)
    env = {
        **os.environ, "HOME": str(home), "TERM": "xterm-256color", "LC_ALL": "C.UTF-8",
        "XDG_STATE_HOME": str(home / "state"), "LS_COLORS": LS_COLORS,
    }
    child = pexpect.spawn(program, [str(root)], env=env, dimensions=(ROWS, COLS))
    for keys in ("", "\x06", "s", "\t"):
        child.send(keys)
        end = time.time() + 1.2
        while time.time() < end:
            try:
                data = child.read_nonblocking(65536, timeout=0.05)
            except pexpect.TIMEOUT:
                continue
            stream.feed(data)
            if b"\x1b[5n" in data:
                child.send("\x1b[0n")
    child.close(force=True)
    return screen


def color(value, default):
    if value == "default":
        return default
    return NAMED.get(value, f"#{value}")


def svg(screen):
    width, height = COLS * CELL_W + 2 * PAD, ROWS * CELL_H + 2 * PAD
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.0f} {height:.0f}" '
        'font-family="ui-monospace, Menlo, Consolas, \'DejaVu Sans Mono\', monospace" font-size="14">',
        f'<rect width="100%" height="100%" rx="8" fill="{BACKGROUND}"/>',
    ]
    for y in range(ROWS):
        x = 0
        while x < COLS:
            cell, start = screen.buffer[y][x], x
            look = lambda c: (c.fg, c.bg, c.bold, c.underscore, c.reverse)
            while x < COLS and look(screen.buffer[y][x]) == look(cell):
                x += 1
            text = "".join(screen.buffer[y][i].data for i in range(start, x))
            fg, bg = color(cell.fg, TEXT), color(cell.bg, BACKGROUND)
            if cell.reverse:
                fg, bg = bg, fg
            left, top, span = PAD + start * CELL_W, PAD + y * CELL_H, (x - start) * CELL_W
            if bg != BACKGROUND:
                out.append(f'<rect x="{left:.1f}" y="{top}" width="{span:.1f}" height="{CELL_H}" fill="{bg}"/>')
            if text.strip():
                style = ' font-weight="bold"' if cell.bold else ""
                style += ' text-decoration="underline"' if cell.underscore else ""
                out.append(
                    f'<text x="{left:.1f}" y="{top + 13.5}" fill="{fg}" textLength="{span:.1f}" '
                    f'xml:space="preserve"{style}>{escape(text)}</text>'
                )
    return "\n".join([*out, "</svg>", ""])


with tempfile.TemporaryDirectory() as tmp:
    root, home = Path(tmp) / "demo", Path(tmp) / "home"
    root.mkdir()
    home.mkdir()
    demo(root)
    Path(sys.argv[2]).write_text(svg(capture(os.path.abspath(sys.argv[1]), root, home)))
