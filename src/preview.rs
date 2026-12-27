use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};

use ansi_to_tui::IntoText;
use ratatui::layout::Size;
use ratatui::text::Text;
use ratatui_image::picker::Picker;
use ratatui_image::protocol::Protocol;

use crate::listing::{self, Show, Sort};
use crate::picture;
use crate::text;

const LINES: usize = 500;
const CUT: &str = "… preview stops here";
const BYTES: u64 = 256 * 1024;
/// Larger files are not given to `bat`, which reads them completely.
const BAT_MAX: u64 = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub path: std::path::PathBuf,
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

pub fn render(target: &Target, picker: &Picker) -> Content {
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
        build(target).map(Content::Text)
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

fn build(target: &Target) -> io::Result<Text<'static>> {
    let meta = fs::metadata(&target.path)?;
    if meta.is_dir() {
        return folder(&target.path, target.show);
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

/// Uses `ls`, so that the colors follow `LS_COLORS` like the shell does.
fn folder(path: &Path, show: Show) -> io::Result<Text<'static>> {
    let mut command = Command::new("ls");
    command.args([
        "-1p",
        "--color=always",
        "--quoting-style=literal",
        "--hide-control-chars",
        "--group-directories-first",
    ]);
    if show.hidden() {
        command.arg("-A");
    }
    if show != Show::All {
        command.arg("--ignore=.git");
    }
    // In the C locale, `ls` shows each non-ASCII letter as `?`.
    command.env("LC_ALL", "C.UTF-8");
    // Without `LS_COLORS`, `ls` gives no colors to a terminal type that it does not know.
    command.env("TERM", "xterm-256color");
    let output = command.arg("--").arg(path).stdin(Stdio::null()).output();
    let Ok(output) = output else {
        return plain_folder(path, show);
    };
    let mut text = output.stdout.into_text().map_err(io::Error::other)?;
    for span in text.lines.iter_mut().flat_map(|line| &mut line.spans) {
        span.style.bg = None;
        span.content = text::sanitize(&span.content).into();
    }
    if text.lines.len() > LINES {
        text.lines.truncate(LINES);
        text.lines.push(CUT.into());
    }
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let first = error.lines().next().unwrap_or("ls failed");
        text.lines.push(text::sanitize(first).into());
    } else if output.stdout.is_empty() {
        let empty = match show {
            Show::NoHidden => "(no visible files)",
            Show::Hidden if path.join(".git").exists() => "(only .git)",
            _ => "(empty folder)",
        };
        text = Text::raw(empty);
    }
    Ok(text)
}

fn plain_folder(path: &Path, show: Show) -> io::Result<Text<'static>> {
    let mut entries = listing::read_folder(path, show)?.entries;
    Sort::Name.apply(&mut entries);
    let mut names: Vec<String> = entries
        .iter()
        .take(LINES)
        .map(|e| {
            let slash = if e.is_dir { "/" } else { "" };
            format!("{}{slash}", text::sanitize(&e.name))
        })
        .collect();
    if entries.len() > LINES {
        names.push(CUT.into());
    }
    Ok(Text::raw(names.join("\n")))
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
        render(&target, &Picker::halfblocks())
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
        assert_eq!(text_of(render(&target(&image), &picker)).height(), 0);
        fs::remove_file(image).unwrap();
        fs::write(tmp.path().join(".env"), "").unwrap();
        let folder = text_of(render(&target(tmp.path()), &picker));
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
        let shown = text_of(render(&target, &Picker::halfblocks())).to_string();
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
