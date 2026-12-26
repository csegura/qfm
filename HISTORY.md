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
