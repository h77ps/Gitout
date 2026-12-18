//! Syntax highlighting of diffs with syntect.

use std::sync::OnceLock;

use gitout_core::model::{FileDiff, LineKind};
use syntect::easy::HighlightLines;
use syntect::highlighting::{Theme, ThemeSet};
use syntect::parsing::SyntaxSet;

/// A run of text in one colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub color: [u8; 3],
}

/// Spans per line per hunk, parallel to `FileDiff::hunks[..].lines`.
pub type Highlighted = Vec<Vec<Vec<Span>>>;

/// Diffs larger than this are not highlighted (keeps the UI responsive).
const MAX_LINES: usize = 10_000;

fn syntaxes() -> &'static SyntaxSet {
    static S: OnceLock<SyntaxSet> = OnceLock::new();
    S.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn theme(dark: bool) -> &'static Theme {
    static T: OnceLock<ThemeSet> = OnceLock::new();
    let ts = T.get_or_init(ThemeSet::load_defaults);
    &ts.themes[if dark { "base16-eighties.dark" } else { "InspiredGitHub" }]
}

/// The syntax for a path, or `None` for plain text and unknown types.
fn syntax_for(path: &str) -> Option<&'static syntect::parsing::SyntaxReference> {
    let ss = syntaxes();
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("");
    let file_name = std::path::Path::new(path).file_name().and_then(|e| e.to_str()).unwrap_or("");
    let syntax = ss.find_syntax_by_extension(ext).or_else(|| ss.find_syntax_by_extension(file_name))?;
    (syntax.name != "Plain Text").then_some(syntax)
}

/// Whole files with more lines than this are not highlighted.
const MAX_FILE_LINES: usize = 30_000;

/// Highlights the lines of a whole file (lines without terminators), one span list per line.
pub fn highlight_lines(path: &str, lines: &[String], dark: bool) -> Option<Vec<Vec<Span>>> {
    if lines.len() > MAX_FILE_LINES {
        return None;
    }
    let (ss, syntax) = (syntaxes(), syntax_for(path)?);
    let mut h = HighlightLines::new(syntax, theme(dark));
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let text = format!("{line}\n");
        let ranges = h.highlight_line(&text, ss).ok()?;
        out.push(
            ranges
                .into_iter()
                .filter_map(|(style, s)| {
                    let s = s.strip_suffix('\n').unwrap_or(s);
                    (!s.is_empty()).then(|| Span {
                        text: s.to_string(),
                        color: [style.foreground.r, style.foreground.g, style.foreground.b],
                    })
                })
                .collect(),
        );
    }
    Some(out)
}

/// Highlights a diff. Old and new sides are highlighted with separate parser
/// states so multi-line constructs stay coherent on each side.
pub fn highlight_diff(diff: &FileDiff, dark: bool) -> Option<Highlighted> {
    if diff.binary || diff.hunks.iter().map(|h| h.lines.len()).sum::<usize>() > MAX_LINES {
        return None;
    }
    let ss = syntaxes();
    let syntax = syntax_for(&diff.path)?;
    let th = theme(dark);
    let mut out = Vec::with_capacity(diff.hunks.len());
    for hunk in &diff.hunks {
        let mut old = HighlightLines::new(syntax, th);
        let mut new = HighlightLines::new(syntax, th);
        let mut lines = Vec::with_capacity(hunk.lines.len());
        for l in &hunk.lines {
            let text = format!("{}\n", l.content);
            let ranges = match l.kind {
                LineKind::Removed => old.highlight_line(&text, ss),
                LineKind::Added => new.highlight_line(&text, ss),
                LineKind::Context => {
                    let _ = old.highlight_line(&text, ss);
                    new.highlight_line(&text, ss)
                }
            }
            .ok()?;
            let spans = ranges
                .into_iter()
                .filter_map(|(style, s)| {
                    let s = s.strip_suffix('\n').unwrap_or(s);
                    (!s.is_empty()).then(|| Span {
                        text: s.to_string(),
                        color: [style.foreground.r, style.foreground.g, style.foreground.b],
                    })
                })
                .collect();
            lines.push(spans);
        }
        out.push(lines);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitout_core::model::{ChangeKind, DiffLine, Hunk};

    fn diff(path: &str) -> FileDiff {
        let l =
            |kind, c: &str| DiffLine { kind, old_lineno: None, new_lineno: None, content: c.into(), no_newline: false };
        FileDiff {
            path: path.into(),
            old_path: None,
            kind: ChangeKind::Modified,
            binary: false,
            truncated: false,
            hunks: vec![Hunk {
                header: String::new(),
                old_start: 1,
                old_lines: 2,
                new_start: 1,
                new_lines: 2,
                lines: vec![
                    l(LineKind::Context, "fn main() {"),
                    l(LineKind::Removed, "    let x = \"a\";"),
                    l(LineKind::Added, "    let y = 2;"),
                ],
            }],
        }
    }

    #[test]
    fn highlights_whole_files_line_by_line() {
        let lines: Vec<String> = ["/* a", "b */ fn x() {}", ""].map(String::from).into();
        let h = highlight_lines("x.rs", &lines, true).unwrap();
        assert_eq!(h.len(), 3);
        for (spans, line) in h.iter().zip(&lines) {
            assert_eq!(spans.iter().map(|s| s.text.as_str()).collect::<String>(), *line);
        }
        // the comment opened on line 1 is still a comment on line 2
        assert_eq!(h[0][0].color, h[1][0].color);
        assert!(highlight_lines("notes.txt", &lines, true).is_none());
    }

    #[test]
    fn highlights_rust_with_matching_shape_and_text() {
        let d = diff("src/main.rs");
        let h = highlight_diff(&d, true).unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].len(), 3);
        for (spans, line) in h[0].iter().zip(&d.hunks[0].lines) {
            let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(joined, line.content);
        }
        // more than one colour on a line with keyword + identifier
        let colors: std::collections::HashSet<_> = h[0][0].iter().map(|s| s.color).collect();
        assert!(colors.len() > 1);
        assert!(highlight_diff(&d, false).is_some());
    }

    #[test]
    fn unknown_or_binary_is_not_highlighted() {
        assert!(highlight_diff(&diff("notes.unknownext"), true).is_none());
        let mut d = diff("a.rs");
        d.binary = true;
        assert!(highlight_diff(&d, true).is_none());
    }
}
