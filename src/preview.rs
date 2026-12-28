use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ansi_to_tui::IntoText;
use ratatui::layout::Size;
use ratatui::text::{Line, Span, Text};
use ratatui_image::picker::Picker;
use ratatui_image::protocol::Protocol;

use crate::colors::Colors;
use crate::listing::{self, Show};
use crate::picture;
use crate::text;

const LINES: usize = 500;
const CUT: &str = "… preview stops here";
const BYTES: u64 = 256 * 1024;
/// Larger files are not given to `bat`, which reads them completely.
const BAT_MAX: u64 = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub path: PathBuf,
    pub line: Option<usize>,
    pub show: Show,
    /// Show `stat` instead of the content.
    pub info: bool,
    /// Room for an image; zero for other files, so that a resize does not reload them.
    pub area: Size,
}

pub enum Content {
    Text(Text<'static>),
    Image { info: String, protocol: Protocol },
}

impl Default for Content {
    fn default() -> Self {
        Self::Text(Text::default())
    }
}

pub fn render(target: &Target, picker: &Picker, colors: &Colors) -> Content {
    let image = !target.info && picture::is_image(&target.path) && target.path.is_file();
    // The image library panics on a pane without room. The size is known after the first draw.
    if image && (target.area.width == 0 || target.area.height == 0) {
        return Content::default();
    }
    let content = if target.info {
        stat(&target.path).map(Content::Text)
    } else if image {
        picture::load(&target.path, target.area, picker)
            .map(|(info, protocol)| Content::Image { info, protocol })
    } else {
        build(target, colors).map(Content::Text)
    };
    content.unwrap_or_else(|e| Content::Text(Text::raw(format!("Cannot preview: {e}"))))
}

fn stat(path: &Path) -> io::Result<Text<'static>> {
    let output = Command::new("stat")
        .arg("--")
        .arg(path)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| io::Error::new(e.kind(), format!("stat: {e}")))?;
    let shown = if output.status.success() {
        output.stdout
    } else {
        output.stderr
    };
    let lines: Vec<String> = String::from_utf8_lossy(&shown)
        .lines()
        .map(text::sanitize)
        .collect();
    Ok(Text::raw(lines.join("\n")))
}

fn build(target: &Target, colors: &Colors) -> io::Result<Text<'static>> {
    let meta = fs::metadata(&target.path)?;
    if meta.is_dir() {
        return folder(&target.path, target.show, colors);
    }
    // Opening a pipe or a device can block for ever.
    if !meta.is_file() {
        return Ok(Text::raw("Special file"));
    }
    let mut head = Vec::new();
    File::open(&target.path)?
        .take(BYTES)
        .read_to_end(&mut head)?;
    if head.contains(&0) {
        return Ok(Text::raw(format!("Binary file, {} bytes", meta.len())));
    }
    let first = target.line.map_or(1, |line| line.saturating_sub(10).max(1));
    if meta.len() <= BAT_MAX
        && let Some(text) = highlighted(&target.path, first, target.line)
    {
        return Ok(text);
    }
    plain(&target.path, first)
}

/// Reads the details of the rows on screen only, so that a large folder does not delay
/// the previews that follow.
fn folder(path: &Path, show: Show, colors: &Colors) -> io::Result<Text<'static>> {
    let mut items = Vec::new();
    let mut unreadable = 0;
    for item in fs::read_dir(path)? {
        match item.and_then(|item| Ok((item.file_type()?, item))) {
            Ok((kind, item)) if show.accepts(&item.file_name()) => {
                // The type comes with the name. Only a link has to be followed.
                let is_dir = kind.is_dir() || (kind.is_symlink() && item.path().is_dir());
                let name = item.file_name().to_string_lossy().to_lowercase();
                items.push((!is_dir, name, item.path()));
            }
            Ok(_) => {}
            Err(_) => unreadable += 1,
        }
    }
    if items.is_empty() && unreadable == 0 {
        let empty = match show {
            Show::NoHidden => "(no visible files)",
            Show::Hidden if path.join(".git").exists() => "(only .git)",
            _ => "(empty folder)",
        };
        return Ok(Text::raw(empty));
    }
    items.sort();
    let cut = items.len() > LINES;
    items.truncate(LINES);
    let (is_file, paths): (Vec<bool>, Vec<PathBuf>) = items
        .into_iter()
        .map(|(file, _, path)| (file, path))
        .unzip();
    let entries = listing::entries(path, &paths);
    // A folder that can be listed but not entered gives names without details.
    unreadable += entries.iter().filter(|e| e.unknown).count();
    let mut lines: Vec<Line> = entries
        .iter()
        .zip(is_file)
        .map(|(entry, is_file)| {
            let slash = if is_file { "" } else { "/" };
            Line::from(vec![
                Span::styled(text::sanitize(&entry.name), colors.style(entry)),
                Span::raw(slash),
            ])
        })
        .collect();
    if cut {
        lines.push(CUT.into());
    }
    if unreadable > 0 {
        lines.push(format!("{unreadable} items could not be read").into());
    }
    Ok(Text::from(lines))
}

/// `None` when `bat` is not installed or fails; the caller then shows plain text.
fn highlighted(path: &Path, first: usize, line: Option<usize>) -> Option<Text<'static>> {
    ["batcat", "bat"].iter().find_map(|program| {
        let mut command = Command::new(program);
        command
            .args([
                "--color=always",
                "--style=numbers",
                "--tabs=4",
                "--paging=never",
                "--wrap=never",
            ])
            .arg(format!("--line-range={first}:{}", first + LINES));
        if let Some(line) = line {
            command.arg(format!("--highlight-line={line}"));
        }
        let output = command
            .arg("--")
            .arg(path)
            .stdin(Stdio::null())
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let mut text = output.stdout.into_text().ok()?;
        // The range holds one line more than is shown, to detect the cut.
        if text.lines.len() > LINES {
            text.lines.truncate(LINES);
            text.lines.push(CUT.into());
        }
        Some(text)
    })
}

/// Reads from line `first` without loading the file, with bounds on lines and bytes.
fn plain(path: &Path, first: usize) -> io::Result<Text<'static>> {
    let mut reader = BufReader::new(File::open(path)?);
    for _ in 1..first {
        if reader.skip_until(b'\n')? == 0 {
            break;
        }
    }
    let mut reader = reader.take(BYTES);
    let mut lines = Vec::new();
    let mut buffer = Vec::new();
    while lines.len() < LINES {
        buffer.clear();
        if reader.read_until(b'\n', &mut buffer)? == 0 {
            break;
        }
        let line = String::from_utf8_lossy(&buffer);
        lines.push(format!(
            "{:>4} {}",
            first + lines.len(),
            line.trim_end_matches(['\r', '\n']).replace('\t', "    ")
        ));
    }
    let cut = reader.limit() == 0 || !reader.into_inner().fill_buf()?.is_empty();
    if cut {
        lines.push(CUT.into());
    }
    Ok(Text::raw(lines.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content(path: &Path, line: Option<usize>) -> Content {
        let target = Target {
            path: path.to_owned(),
            line,
            show: Show::Hidden,
            info: false,
            area: Size::new(40, 20),
        };
        render(&target, &Picker::halfblocks(), &Colors::from_env())
    }

    fn text_of(content: Content) -> Text<'static> {
        match content {
            Content::Text(text) => text,
            Content::Image { info, .. } => panic!("image: {info}"),
        }
    }

    fn shown(path: &Path) -> String {
        text_of(content(path, None)).to_string()
    }

    #[test]
    fn describes_binary_and_missing_files() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("bin"), b"a\0b").unwrap();
        assert_eq!(shown(&tmp.path().join("bin")), "Binary file, 3 bytes");
        assert!(shown(&tmp.path().join("none")).starts_with("Cannot preview"));
    }

    #[test]
    fn shows_a_line_deep_in_a_large_file_and_marks_the_cut() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("big");
        let body: String = (1..=200_000).map(|i| format!("row{i}\n")).collect();
        fs::write(&path, body).unwrap();
        let text = text_of(content(&path, Some(150_000))).to_string();
        assert!(text.contains("row150000\n"));
        assert!(text.ends_with(CUT));
    }

    #[test]
    fn folder_preview_lists_names() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("d")).unwrap();
        fs::write(tmp.path().join("f"), "").unwrap();
        assert_eq!(shown(tmp.path()), "d/\nf");
    }

    #[test]
    fn a_folder_that_cannot_be_entered_says_so() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("closed");
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("file"), "").unwrap();
        fs::set_permissions(&dir, PermissionsExt::from_mode(0o444)).unwrap();
        let shown = shown(&dir);
        fs::set_permissions(&dir, PermissionsExt::from_mode(0o755)).unwrap();
        assert_eq!(shown, "sub/\nfile\n2 items could not be read");
    }

    #[test]
    fn a_large_folder_is_cut_with_folders_first() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..LINES {
            fs::write(tmp.path().join(format!("f{i:03}")), "").unwrap();
        }
        fs::create_dir(tmp.path().join("zz")).unwrap();
        let shown = shown(tmp.path());
        assert!(shown.starts_with("zz/\nf000\n"));
        assert!(shown.ends_with(&format!("f498\n{CUT}")));
    }

    #[test]
    fn a_pane_without_room_and_hidden_only_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let image = tmp.path().join("a.png");
        image::RgbImage::new(3, 3).save(&image).unwrap();
        let target = |path: &Path| Target {
            path: path.to_owned(),
            line: None,
            show: Show::NoHidden,
            info: false,
            area: Size::ZERO,
        };
        let picker = Picker::halfblocks();
        let colors = Colors::from_env();
        assert_eq!(
            text_of(render(&target(&image), &picker, &colors)).height(),
            0
        );
        fs::remove_file(image).unwrap();
        fs::write(tmp.path().join(".env"), "").unwrap();
        let folder = text_of(render(&target(tmp.path()), &picker, &colors));
        assert_eq!(folder.to_string(), "(no visible files)");
    }

    #[test]
    fn info_shows_stat() {
        let tmp = tempfile::tempdir().unwrap();
        let target = Target {
            path: tmp.path().to_owned(),
            line: None,
            show: Show::Hidden,
            info: true,
            area: Size::ZERO,
        };
        let shown = render(&target, &Picker::halfblocks(), &Colors::from_env());
        let shown = text_of(shown).to_string();
        assert!(shown.contains("Modify:") && shown.contains("Access:"));
    }

    #[test]
    fn folder_preview_is_colored() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("d")).unwrap();
        let text = text_of(content(tmp.path(), None));
        let colored = |span: &ratatui::text::Span| span.style.fg.is_some();
        assert!(text.lines[0].spans.iter().any(colored), "{text:?}");
    }

    #[test]
    fn shows_images_and_reports_broken_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let good = tmp.path().join("good.png");
        image::RgbImage::new(30, 20).save(&good).unwrap();
        let Content::Image { info, .. } = content(&good, None) else {
            panic!("no image");
        };
        assert!(info.starts_with("30 x 20 px"));
        fs::write(tmp.path().join("bad.png"), "not an image").unwrap();
        assert!(shown(&tmp.path().join("bad.png")).starts_with("Cannot preview"));
    }
}
