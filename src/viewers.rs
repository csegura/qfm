//! The programs that show some kinds of files, from `view` lines of the user's file.

use std::path::Path;

pub const TEMPLATE: &str = "
# Viewers: Enter opens a file with one of these extensions in the program, Ctrl+E still edits it.
# view extension extension = program arguments
# view csv tsv xlsx docx = qv
# view db sqlite sqlite3 = qsql
";

#[derive(Debug, Default)]
pub struct Viewers(Vec<(String, Vec<String>)>);

impl Viewers {
    pub fn is_line(line: &str) -> bool {
        line.strip_prefix("view")
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t', '=']))
    }

    /// A wrong line registers nothing and is reported.
    pub fn parse(text: &str) -> (Self, Vec<(usize, String)>) {
        let mut viewers = Self::default();
        let mut problems = Vec::new();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            if Self::is_line(line)
                && let Err(e) = viewers.add(&line["view".len()..])
            {
                problems.push((number + 1, e));
            }
        }
        (viewers, problems)
    }

    /// The program and its arguments for this file, without the file itself.
    pub fn command(&self, path: &Path) -> Option<&[String]> {
        let extension = path.extension()?.to_str()?.to_lowercase();
        let found = self.0.iter().find(|(known, _)| *known == extension);
        found.map(|(_, command)| command.as_slice())
    }

    fn add(&mut self, rest: &str) -> Result<(), String> {
        const USAGE: &str = "write: view csv xlsx = program";
        let (extensions, command) = rest.split_once('=').ok_or(USAGE)?;
        let command: Vec<String> = command.split_whitespace().map(str::to_owned).collect();
        let mut added: Vec<String> = Vec::new();
        for word in extensions.split_whitespace() {
            let extension = word.strip_prefix('.').unwrap_or(word).to_lowercase();
            let allowed = |c: char| c.is_alphanumeric() || "_-+~".contains(c);
            if extension.is_empty() || !extension.chars().all(allowed) {
                return Err(format!("'{word}' is not an extension"));
            }
            let known = self.0.iter().any(|(known, _)| *known == extension);
            if known || added.contains(&extension) {
                return Err(format!("'{extension}' has two viewers"));
            }
            added.push(extension);
        }
        if added.is_empty() || command.is_empty() {
            return Err(USAGE.to_owned());
        }
        let entries = added
            .into_iter()
            .map(|extension| (extension, command.clone()));
        self.0.extend(entries);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(viewers: &Viewers, name: &str) -> Option<String> {
        viewers
            .command(Path::new(name))
            .map(|words| words.join(" "))
    }

    #[test]
    fn matches_the_extension_in_any_case() {
        let (viewers, problems) =
            Viewers::parse("sort = f5\nview .CSV xlsx = qv\n view\tdb = qsql -w\n");
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(command(&viewers, "/a/data.Csv").as_deref(), Some("qv"));
        assert_eq!(command(&viewers, "x.db").as_deref(), Some("qsql -w"));
        assert_eq!(command(&viewers, "csv"), None);
        assert_eq!(command(&viewers, ".csv"), None);
    }

    #[test]
    fn the_examples_of_the_template_are_valid() {
        let examples: String = TEMPLATE
            .lines()
            .filter(|line| line.starts_with("# view ") && !line.contains("program"))
            .map(|line| format!("{}\n", line.trim_start_matches("# ")))
            .collect();
        let (viewers, problems) = Viewers::parse(&examples);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(command(&viewers, "a.xlsx").as_deref(), Some("qv"));
        assert_eq!(command(&viewers, "a.sqlite3").as_deref(), Some("qsql"));
    }

    #[test]
    fn wrong_lines_are_reported_and_register_nothing() {
        let text = "view csv\nview = qv\nview a =\nview b tar.gz = x\nview c c = x\nview d = x\nview d = y\nview *e = x\nview e;f = x\nview e: = x";
        let (viewers, problems) = Viewers::parse(text);
        let lines: Vec<usize> = problems.iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, [1, 2, 3, 4, 5, 7, 8, 9, 10], "{problems:?}");
        assert_eq!(command(&viewers, "f.b"), None);
        assert_eq!(command(&viewers, "f.d").as_deref(), Some("x"));
        assert!(!Viewers::is_line("viewer = f3"));
    }
}
