"""Drives the real binary in a PTY. Usage: python3 tests/tui_test.py PATH_TO_QFM [SCENARIO...]

The scenarios run at the same time, each with its own files, home folder and settings.
"""

import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ProcessPoolExecutor
from inspect import signature
from pathlib import Path

import pexpect
import pyte

QFM = os.path.abspath(sys.argv[1])
COLS, ROWS = 120, 24
ESC, ENTER, LEFT, DOWN, DELETE = "\x1b", "\r", "\x1b[D", "\x1b[B", "\x1b[3~"
SHIFT_UP, SHIFT_DOWN = "\x1b[1;2A", "\x1b[1;2B"
ENV = {}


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
    assert ".git/" not in t.text()
    t.see("deeper/")  # preview of a folder
    t.send(DOWN)
    t.send(DOWN)
    t.see("changed content")
    t.send("\x1bh")
    t.gone(".secret")
    t.see("no hidden")
    t.send("\x1bh")
    t.see(".secret", ".git/", "with .git")
    t.send("\x1bh")
    t.gone(".git/")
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


def viewers(root, out):
    log = out / "viewer.log"
    viewer = out / "viewer"
    viewer.write_text(f'#!/bin/sh\necho "$@" >> {log}\n')
    viewer.chmod(0o755)
    editor = out / "editor"
    editor.write_text(f'#!/bin/sh\necho "edit $@" >> {log}\n')
    editor.chmod(0o755)
    (root / "zz data.CSV").write_text("a,b\n")
    (root / "zz.db").write_text("x")
    file = Path(ENV["XDG_CONFIG_HOME"]) / "qfm/keys.conf"
    file.parent.mkdir()
    sleeper = out / "sleeper"
    sleeper.write_text("#!/bin/sh\necho RUNNING\nexec sleep 20\n")
    sleeper.chmod(0o755)
    (root / "zz.log").write_text("x")
    file.write_text(
        f"view csv = {viewer} --flag\nview db = no-such-viewer\nview log = {sleeper}\n"
    )
    t = Terminal(root, env={**ENV, "EDITOR": str(editor)})
    t.see("zz data.CSV")
    t.send("zzdata")
    t.send(ENTER)
    t.wait(lambda _: log.exists(), "viewer ran")
    path = root / "zz data.CSV"
    assert log.read_text().splitlines() == [f"--flag {path}"]
    t.send(ctrl("e"))
    t.wait(lambda _: len(log.read_text().splitlines()) == 2, "editor ran")
    assert log.read_text().splitlines()[1] == f"edit {path}"
    t.send(ESC)
    t.send("zzdb")
    t.send(ENTER)
    t.see("no-such-viewer:")
    t.send(ESC)
    t.send("zzlog")
    t.send(ENTER)
    t.see("RUNNING")
    t.send(ctrl("c"))
    t.see("sleeper ended with signal", "BROWSE")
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


def scroll_preview(root):
    (root / "long.txt").write_text("".join(f"row {i}\n" for i in range(200)))
    t = Terminal(root)
    t.see("sub/")
    t.send("long")
    t.see("row 0")
    t.send(SHIFT_DOWN)
    t.gone("row 0")
    t.see("row 15")
    t.send(SHIFT_UP)
    t.see("row 0")
    t.send("\x1b[1;3B")
    t.gone("row 0")
    t.send("\x1b[1;3A")
    t.see("row 0")
    t.send(ctrl("q"))
    assert t.closed() == 0


def change_files(root):
    trash = Path(ENV["XDG_DATA_HOME"]) / "Trash"
    t = Terminal(root)
    t.see("sub/")
    t.send(ctrl("n"))
    t.see("New (end with")
    t.send("made/" + ENTER)
    t.see("Created made")
    assert (root / "made").is_dir()
    t.send(ctrl("n") + "note?" + ENTER)
    t.see("Created note?")
    t.send("\x1br")
    t.see("Rename to> note?")
    t.send("\x7f2" + ENTER)
    t.see("Renamed to note2")
    t.send("\x1bw")
    t.see("1 to copy")
    t.send("made" + ENTER)
    t.see("nothing to show")
    t.send("\x1bv")
    t.see("Copied 1 items")
    t.send("\x1bv")
    t.see("First press")
    assert (root / "made/note2").is_file() and (root / "note2").is_file()
    t.send(DELETE)
    t.see("to the trash?", "made/note2")
    t.send("n")
    t.gone("to the trash?")
    assert (root / "made/note2").exists()
    t.send(DELETE + "y")
    t.see("Moved to the trash: 1 items")
    assert not (root / "made/note2").exists() and (trash / "files/note2").exists()
    t.send(LEFT)
    t.see("note2")
    t.send("note2")
    t.send("\x1bx")
    t.see("1 to move")
    t.send(ESC)
    t.send("made" + ENTER)
    t.see("nothing to show")
    t.send("\x1bv")
    t.see("Moved 1 items")
    assert (root / "made/note2").exists() and not (root / "note2").exists()
    t.send(ctrl("q"))
    assert t.closed() == 0


def move_to_another_drive(root, out):
    memory = Path("/dev/shm")
    if not memory.is_dir() or memory.stat().st_dev == root.stat().st_dev:
        print("SKIPPED move_to_another_drive: no second drive")
        return
    trash = Path(ENV["XDG_DATA_HOME"]) / "Trash/files"
    fake = out / "fake-zoxide"
    fake.mkdir()
    with tempfile.TemporaryDirectory(dir=memory) as other:
        (fake / "zoxide").write_text(f"#!/bin/sh\necho {other}\n")
        (fake / "zoxide").chmod(0o755)
        t = Terminal(root, env={**ENV, "PATH": f"{fake}:{ENV['PATH']}"})
        t.see("sub/")
        t.send("\x1bx")
        t.see("Took sub")
        t.send("\x1bz")
        t.see("Jump to>", Path(other).name)
        t.send(ENTER)
        t.see("nothing to show")
        t.send("\x1bv")
        t.see("Moved 1 items to another drive; the originals are in the trash")
        assert (Path(other) / "sub/inner.txt").read_text().startswith("first")
        assert not (root / "sub").exists() and (trash / "sub/inner.txt").exists()
        t.send(ctrl("q"))
        assert t.closed() == 0


def refresh_size_and_jump(root, out):
    fake = out / "fake-zoxide"
    fake.mkdir()
    (fake / "zoxide").write_text(f"#!/bin/sh\necho {root}/sub/deeper\necho {root}/sub\n")
    (fake / "zoxide").chmod(0o755)
    t = Terminal(root, env={**ENV, "PATH": f"{fake}:{ENV['PATH']}"})
    t.see("sub/")
    (root / "appears.txt").write_text("x")
    # A busy machine makes the refresh wait longer, by design.
    t.wait(lambda s: "appears.txt" in s, "refresh", seconds=15)
    t.send("\x1bs")
    t.see("23 B in 1 folders")
    t.send("\x1bz")
    t.see("Jump to>", "/sub/deeper/")
    t.send("deeper" + ENTER)
    t.see("nothing to show")
    t.send(ctrl("q"))
    assert t.closed() == 0
    t = Terminal(root, env={**ENV, "PATH": str(out)})
    t.see("sub/")
    t.send("\x1bz")
    t.see("zoxide:")
    t.send(ctrl("q"))
    assert t.closed() == 0


def own_keys(root):
    template = subprocess.run([QFM, "--print-keys"], capture_output=True, text=True, check=True)
    assert "# rename = f2, alt+r" in template.stdout
    file = Path(ENV["XDG_CONFIG_HOME"]) / "qfm/keys.conf"
    file.parent.mkdir()
    file.write_text(template.stdout + "sort = f5\nmark = ctrl+t\nhelp = f3\n")
    t = Terminal(root)
    t.see("sub/", "Ctrl+T mark")
    t.send("\x1b[15~")
    t.see("sort: size")
    t.send(ctrl("s"))
    t.send(ctrl("t"))
    t.see("sort: size", "1 marked")
    t.send(ctrl("a"))
    t.see("4 marked")
    t.send(ESC)
    t.gone("4 marked")
    t.send("?")
    t.see("F5", "? F3")
    t.send(ctrl("q"))
    assert t.closed() == 0
    file.unlink()
    file.symlink_to("/missing/keys.conf")
    t = Terminal(root)
    t.see("Cannot read", "keys.conf")
    t.send(ctrl("q"))
    assert t.closed() == 0
    file.unlink()
    file.write_text("sort = x\nfly = f9\n")
    t = Terminal(root)
    t.see("keys.conf line 1: 'x' needs ctrl or alt", "(and 1 more)")
    t.send(ctrl("q"))
    assert t.closed() == 0


def settings_are_remembered(root, out):
    settings = {**ENV, "XDG_STATE_HOME": str(out / "state")}
    t = Terminal(root, env=settings)
    t.see("sub/")
    t.send(ctrl("s"))
    t.see("sort: size")
    t.send(DOWN + DOWN)
    t.see("BROWSE  3/")
    t.send(ctrl("q"))
    assert t.closed() == 0
    t = Terminal(root, env=settings)
    t.see("sort: size", "BROWSE  3/")
    t.send(ctrl("q"))
    assert t.closed() == 0


SCENARIOS = [
    browse,
    navigate_and_change_dir,
    quit_writes_nothing,
    recursive_lists,
    search_and_edit,
    missing_tools_are_reported,
    image_preview,
    open_and_copy,
    info_preview_and_code,
    mark_and_fix_permissions,
    scroll_preview,
    change_files,
    move_to_another_drive,
    refresh_size_and_jump,
    settings_are_remembered,
    own_keys,
    bad_start,
    terminal_loss_ends_the_process,
    viewers,
]


def run(number):
    scenario = SCENARIOS[number]
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp).resolve()
        folders = {name: base / name for name in ("tree", "scratch", "home", "state", "data", "config")}
        for folder in folders.values():
            folder.mkdir()
        ENV.clear()
        ENV.update(
            os.environ,
            HOME=str(folders["home"]),
            XDG_STATE_HOME=str(folders["state"]),
            XDG_DATA_HOME=str(folders["data"]),
            XDG_CONFIG_HOME=str(folders["config"]),
            TERM="xterm-256color",
            LC_ALL="C.UTF-8",
        )
        make_tree(folders["tree"])
        places = [folders["tree"], folders["scratch"]]
        scenario(*places[: len(signature(scenario).parameters)])


if __name__ == "__main__":
    chosen = [n for n, s in enumerate(SCENARIOS) if s.__name__ in sys.argv[2:] or not sys.argv[2:]]
    if not chosen:
        sys.exit("no such scenario")
    with ProcessPoolExecutor(max_workers=min(6, os.cpu_count() or 1)) as pool:
        jobs = [pool.submit(run, number) for number in chosen]
    failed = 0
    for scenario, job in zip([SCENARIOS[number] for number in chosen], jobs):
        if error := job.exception():
            failed += 1
            print(f"FAILED {scenario.__name__}: {error!r}\n{error}\n{error.__cause__}")
    if failed:
        sys.exit(f"{failed} scenarios failed")
    print(f"TUI tests passed ({len(chosen)} scenarios)")
