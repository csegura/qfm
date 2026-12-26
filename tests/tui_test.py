"""Drives the real binary in a PTY. Usage: python3 tests/tui_test.py PATH_TO_QFM"""

import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import pexpect
import pyte

QFM = os.path.abspath(sys.argv[1])
COLS, ROWS = 120, 24
ESC, ENTER, LEFT, DOWN, END = "\x1b", "\r", "\x1b[D", "\x1b[B", "\x1b[F"


def ctrl(letter):
    return chr(ord(letter) - ord("a") + 1)


class Terminal:
    def __init__(self, cwd, *args, env=None):
        self.screen = pyte.Screen(COLS, ROWS)
        self.stream = pyte.ByteStream(self.screen)
        self.raw = b""
        self.child = pexpect.spawn(
            QFM, list(args), cwd=str(cwd), dimensions=(ROWS, COLS), env=env or ENV
        )

    def pump(self, seconds=0.1):
        end = time.time() + seconds
        while time.time() < end:
            try:
                data = self.child.read_nonblocking(65536, timeout=0.05)
            except pexpect.TIMEOUT:
                continue
            except pexpect.EOF:
                return
            self.raw += data
            self.stream.feed(data)
            if b"\x1b[5n" in data:
                self.child.send("\x1b[0n")

    def text(self):
        return "\n".join(self.screen.display)

    def wait(self, predicate, what, seconds=5):
        end = time.time() + seconds
        while time.time() < end:
            self.pump()
            if predicate(self.text()):
                return
        raise AssertionError(f"timeout: {what}\n{self.text()}")

    def see(self, *words):
        self.wait(lambda t: all(w in t for w in words), f"see {words}")

    def gone(self, word):
        self.wait(lambda t: word not in t, f"gone {word}")

    def row(self, word):
        return next(line for line in self.screen.display if word in line)

    def send(self, keys):
        self.child.send(keys)
        self.pump(0.15)

    def closed(self, seconds=5):
        end = time.time() + seconds
        while self.child.isalive() and time.time() < end:
            self.pump()
        assert not self.child.isalive(), "process did not end"
        return self.child.exitstatus


def make_tree(root):
    (root / "sub" / "deeper").mkdir(parents=True)
    (root / "sub" / "inner.txt").write_text("first\nneedle here\nlast\n")
    (root / "alpha.txt").write_text("alpha content\n")
    (root / "big.bin").write_bytes(b"\0" * 5000)
    (root / ".secret").write_text("s\n")
    git = ["git", "-C", str(root), "-c", "user.name=t", "-c", "user.email=t@t"]
    subprocess.run([*git, "init", "-q", "-b", "trunk"], check=True)
    subprocess.run([*git, "add", "sub", "alpha.txt"], check=True)
    subprocess.run([*git, "commit", "-qm", "init"], check=True)
    (root / "alpha.txt").write_text("changed content\n")


def browse(root):
    t = Terminal(root)
    t.see("sub/", "alpha.txt", "big.bin", ".secret", "git: trunk")
    t.wait(lambda s: "M alpha.txt" in s and "? big.bin" in s, "git marks")
    t.send(DOWN)
    t.see("deeper/")  # preview of a folder
    t.send(DOWN)
    t.send(DOWN)
    t.see("changed content")
    t.send("\x1bh")
    t.gone(".secret")
    t.see("no hidden")
    t.send("\x1bh")
    t.see(".secret")
    t.send(ctrl("s"))
    t.see("sort: size")
    t.wait(lambda s: s.index("big.bin") < s.index("alpha.txt"), "size order")
    t.send("alp")
    t.gone("big.bin")
    t.send(ESC)
    t.see("big.bin")
    t.send(ESC)
    assert t.closed() == 0
    assert b"\x1b[?1049l" in t.raw, "alternate screen not left"


def navigate_and_change_dir(root, out):
    target = out / "cwd"
    t = Terminal(root, "--cwd-file", str(target))
    t.see("sub/")
    t.send(DOWN)
    t.send(ENTER)
    t.see("inner.txt", "deeper/")
    t.send(LEFT)
    t.see("alpha.txt")
    t.wait(lambda _: t.screen.buffer[t.screen.display.index(t.row("sub/"))][4].bg != "default", "cursor on sub")
    t.send(ENTER)
    t.see("inner.txt")
    t.send(ctrl("x"))
    assert t.closed() == 0
    assert target.read_text() == str(root / "sub")


def quit_writes_nothing(root, out):
    target = out / "none"
    t = Terminal(root, "--cwd-file", str(target))
    t.see("sub/")
    t.send(ctrl("q"))
    assert t.closed() == 0
    assert not target.exists()


def recursive_lists(root):
    t = Terminal(root)
    t.see("sub/")
    t.send(ctrl("f"))
    t.see("Files>", "sub/inner.txt")
    t.gone("sub/deeper/")
    t.send(ctrl("d"))
    t.see("Folders>", "sub/deeper/")
    t.send("deep")
    t.send(ENTER)
    t.see(str(root / "sub" / "deeper"), "nothing to show")
    t.send(ctrl("q"))
    t.closed()


def search_and_edit(root, out):
    log = out / "editor.log"
    editor = out / "editor"
    editor.write_text(f'#!/bin/sh\necho "$@" >> {log}\necho EDITOR-RAN\n')
    editor.chmod(0o755)
    t = Terminal(root, env={**ENV, "EDITOR": str(editor)})
    t.see("sub/")
    t.send(ctrl("g"))
    t.see("Search text (skips ignored files)>")
    t.send("needle")
    t.see("sub/inner.txt:2", "needle here", "first")
    t.send(ENTER)
    t.wait(lambda _: log.exists(), "editor ran")
    assert log.read_text().split() == ["+2", str(root / "sub" / "inner.txt")]
    t.see("Search text (skips ignored files)>", "sub/inner.txt:2", "SEARCH")  # key hints, so no error
    t.send(ESC)
    t.see("alpha.txt")
    t.send("alpha")
    t.send(ctrl("e"))
    t.wait(lambda _: len(log.read_text().splitlines()) == 2, "editor ran again")
    assert log.read_text().splitlines()[1] == str(root / "alpha.txt")
    t.send(ctrl("q"))
    assert t.closed() == 0


def missing_tools_are_reported(root, out):
    t = Terminal(root, env={**ENV, "PATH": str(out), "EDITOR": "no-such-editor"})
    t.see("alpha.txt", "git:")
    t.send(ctrl("g"))
    t.send("needle")
    t.see("rg:")
    t.send(ESC)
    t.send("alpha")
    t.see("changed content")  # plain preview without bat
    t.send(ENTER)
    t.see("no-such-editor")
    t.send(ctrl("q"))
    assert t.closed() == 0


def image_preview(root):
    # A 1x1 PNG.
    png = bytes.fromhex(
        "89504e470d0a1a0a0000000d4948445200000001000000010802000000907753de"
        "0000000c49444154789c63f8cfc0000003010100c9fe92ef0000000049454e44ae426082"
    )
    (root / "dot.png").write_bytes(png)
    t = Terminal(root)
    t.see("sub/")
    t.send("dotpng")
    t.see("1 x 1 px")
    t.send(ESC)
    t.gone("1 x 1 px")
    t.send(ctrl("q"))
    assert t.closed() == 0
    (root / "dot.png").unlink()


def open_and_copy(root, out):
    # Stand-ins, so that the test opens no window and keeps the clipboard.
    fake = out / "fake"
    fake.mkdir()
    opened, copied = out / "opened", out / "copied"
    for name, body in (
        ("explorer.exe", f'printf "%s" "$1" > {opened}; exit 1'),
        ("clip.exe", f"cat > {copied}"),
        ("wslpath", 'printf "W:%s\\n" "$2"'),
    ):
        (fake / name).write_text(f"#!/bin/sh\n{body}\n")
        (fake / name).chmod(0o755)
    t = Terminal(root, env={**ENV, "PATH": f"{fake}:{ENV['PATH']}"})
    t.see("sub/")
    t.send("alpha")
    t.see("changed content")
    t.send(ctrl("o"))
    t.wait(lambda s: "Opening" in s and opened.exists(), "opened")
    assert opened.read_text() == f"W:{root / 'alpha.txt'}"
    t.send(ctrl("y"))
    t.see("Copied")
    assert copied.read_bytes().decode("utf-16") == str(root / "alpha.txt")
    t.send("\x1by")
    t.see("Copied W:")
    (fake / "explorer.exe").write_text("#!/bin/sh\necho interop failed >&2\nexit 1\n")
    t.send(ctrl("o"))
    t.see("explorer.exe: interop failed")
    t.send(ctrl("q"))
    assert t.closed() == 0


def info_preview_and_code(root, out):
    fake = out / "fake-code"
    fake.mkdir()
    opened = out / "code-opened"
    (fake / "code").write_text(f'#!/bin/sh\nprintf "%s" "$1" > {opened}\n')
    (fake / "code").chmod(0o755)
    t = Terminal(root, env={**ENV, "PATH": f"{fake}:{ENV['PATH']}"})
    t.see("sub/")
    t.send("alpha")
    t.see("changed content", "-rw-")
    t.send(ESC)
    t.send("\x1bOP")
    t.see("Keys", "search inside files")
    t.send(ESC)
    t.gone("search inside files")
    t.send("?")
    t.see("search inside files")
    t.send("x")
    t.gone("search inside files")
    t.send("alpha")
    t.see("Alt+k help")
    t.send("\x1bk")
    t.see("search inside files")
    t.send("x")
    t.gone("search inside files")
    t.send("\x1bp")
    t.gone("changed content")
    t.send("\x1bi")
    t.see("Modify:", "Access:")
    t.send(ESC)
    t.gone("Modify:")
    t.send("\x1bp")
    t.see("changed content")
    t.send("\x1bc")
    t.wait(lambda s: "Opening VS Code" in s and opened.exists(), "code")
    assert opened.read_text() == str(root)
    t.send(ctrl("q"))
    assert t.closed() == 0


def mark_and_fix_permissions(root):
    target = root / "loose"
    target.mkdir(mode=0o777)
    (target / "note").write_text("x")
    (target / "run").write_text("#!/bin/sh\n")
    for path in (target, target / "note", target / "run"):
        path.chmod(0o777)
    mode = lambda p: p.stat().st_mode & 0o777
    t = Terminal(root)
    t.see("sub/")
    t.send("loose")
    t.send("\t")
    t.see("1 marked")
    t.send("\x1bm")
    t.see("Fix permissions", "3 items", "777 -> 644")
    t.send("n")
    t.see("Nothing was changed")
    assert mode(target / "note") == 0o777
    t.send("\x1bm")
    t.see("Fix permissions")
    t.send("y")
    t.see("Changed 3 items")
    assert (mode(target), mode(target / "note"), mode(target / "run")) == (0o755, 0o644, 0o755)
    t.send(ctrl("q"))
    assert t.closed() == 0
    shutil.rmtree(target)


def bad_start(root):
    result = subprocess.run([QFM, str(root / "nope")], capture_output=True, text=True)
    assert result.returncode == 1 and "nope" in result.stderr, result


def terminal_loss_ends_the_process(root):
    for action in ("close", "term"):
        t = Terminal(root)
        t.see("sub/")
        if action == "close":
            t.child.ptyproc.fileobj.close()  # the terminal goes away
            t.child.ptyproc.closed = True
            t.child.child_fd = -1
            t.child.closed = True
        else:
            os.kill(t.child.pid, signal.SIGTERM)
        end = time.time() + 6
        while os.waitpid(t.child.pid, os.WNOHANG)[0] == 0:
            assert time.time() < end, f"still running after {action}"
            time.sleep(0.1)
        t.child.terminated = True


with tempfile.TemporaryDirectory() as tmp:
    base = Path(tmp).resolve()
    tree, scratch, home = base / "tree", base / "scratch", base / "home"
    for folder in (tree, scratch, home):
        folder.mkdir()
    ENV = {**os.environ, "HOME": str(home), "TERM": "xterm-256color", "LC_ALL": "C.UTF-8"}
    make_tree(tree)
    try:
        browse(tree)
        navigate_and_change_dir(tree, scratch)
        quit_writes_nothing(tree, scratch)
        recursive_lists(tree)
        search_and_edit(tree, scratch)
        missing_tools_are_reported(tree, scratch)
        image_preview(tree)
        open_and_copy(tree, scratch)
        info_preview_and_code(tree, scratch)
        mark_and_fix_permissions(tree)
        bad_start(tree)
        terminal_loss_ends_the_process(tree)
    finally:
        shutil.rmtree(tree, ignore_errors=True)
print("TUI tests passed")
