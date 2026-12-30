# History

## 2026-12-26

- Build qfm with its own ratatui screen instead of wrapping fzf, to allow more keys, git marks and content search.
- Keep the old zsh function as `fm_fzf`, so hosts without the binary still have a file manager.
- Repaint after the editor without `Terminal::clear`, because its cursor position query failed and hid the editor's result.
- Do not let background errors replace a message on screen, because a late `git` error hid an editor error.
- List folder previews with `ls`, so their colors follow `LS_COLORS` as in the shell.
- Add image previews with `ratatui-image` 12.0 (stable, not the 13.0 release candidate), without the chafa system library.
- Clear the screen when an image preview is replaced, so that no image remains on screen.
- Keep messages that describe an incomplete list on screen until the list changes, because the next key removed them.
- Let content search follow ignore files, and say so in the prompt.
- Color the main list from `LS_COLORS`, to match the folder preview.
- Decide `755` or `644` from the file content, because every Windows file looks executable.
- Let the permission fix only remove bits, because a fixed target mode made a `640` secret readable by everyone.
- Check mode and path again before each `chmod`, because files can change while the question is open.
- Ship the Debian package with a static musl binary, because a normal build needs glibc 2.39.
- Build the package with `dpkg-deb` in a script, to avoid another cargo tool.
- Leave out `LS_COLORS` backgrounds and use one cursor color, because both made blocks in the list.
- Open files through `explorer.exe`, not `cmd.exe /c start`, so that no shell reads the file name.
- Send UTF-16 to `clip.exe`, because it reads other input with the Windows code page.
- Open the current folder, not the selected one, in VS Code, so that the target does not change with the cursor.
- Replace the key buttons in the footer with a popup on `?`, Alt+K or F1, because two rows of keys were too busy.
- Show `?` or Alt+K in the footer, because some terminals keep F1.
- Shorten the size and date columns in narrow lists, because they disappeared below 91 terminal columns with the preview open.
- Publish the repository as public with one initial commit; strip local paths from the release binary.
- Scroll the preview with Shift and the arrows too, because Windows Terminal and tmux keep Alt with the arrows.
- Never replace an item in a file operation, and give a copy its name only when it is complete, so that no mistake or cancel loses data.
- Write the trash code instead of using the `trash` crate, because that crate is unmaintained.
- Look for folder changes by reading the folder again, because inotify does not see changes that Windows makes on `/mnt`.
- Hide `.git` by default, because it was the first row of every repository.
- Replace `chrono` with `jiff`, because `chrono` is unmaintained (RUSTSEC-2026-0543).
- Show the help in two columns on wide screens, because the longer key list did not fit in 24 rows.
- Run the terminal test scenarios at the same time, each with its own home folder.
- Test the packaged binary in CI on amd64 and arm64, because it is the one that people install.
- License the code under MIT.
- Put the original in the trash after a move to another drive, because deleting it lost files that were added during the copy.
- Refuse a yes when the question does not fit on the screen, because nobody could read what it was for.

## 2026-12-27
- Use one table for key names, defaults, help and messages, so that the screen shows the keys of the user's file.
- Read keys from a simple `action = key` file instead of TOML, to avoid a dependency for one list.
- Keep Enter, Esc and Backspace fixed, because a wrong file could otherwise leave a question without an answer.
- Show the mark key in the footer and add Ctrl+A, because nobody could see how to select files.
- Color size by unit and date by age, so that large and new files stand out.
- Refuse keys that a terminal sends as another key, because `ctrl+alt+m` ran Enter instead of the chosen action.
- Remove the mark of an item that leaves the list, because the trash and move also took items that were hidden.
- Give `ls` a known terminal type, because folder previews had no colors when `LS_COLORS` was not set.

## 2026-12-28
- Read file details once, and 16 at a time, because one read takes 3 ms on a Windows drive and a folder of 5,000 files blocked the screen for 16 s.
- Build the folder preview in qfm instead of running `ls`, because `ls --color` took 7 s for a large folder and delayed every later preview.

## 2026-12-30
- Let `view` lines of `keys.conf` choose a program per extension, because `qv` and `qsql` show spreadsheets and databases that an editor cannot.
