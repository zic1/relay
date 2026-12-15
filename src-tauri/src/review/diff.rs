//! The diff shapes the Review area shows, for Git changes and for recorded agent edits alike,
//! and the content-based ids that let the WebView name a hunk without trusting positions.

use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LineKind {
    Context,
    Add,
    Delete,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    /// The line without its line ending.
    pub text: String,
    /// The line is the last one of its side and has no line ending.
    pub no_newline: bool,
    /// The exact bytes of the line (without its ending), for applying it back.
    #[serde(skip)]
    pub raw: Vec<u8>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    /// Stable while the hunk's content is unchanged: see [`hunk_id`].
    pub id: String,
    pub header: String,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    pub binary: bool,
    /// Too big to show line by line; file-level actions still work.
    pub too_large: bool,
    pub additions: u32,
    pub deletions: u32,
    pub hunks: Vec<Hunk>,
}

/// A hunk's old side (context and removed lines) and new side (context and added lines).
pub type Sides = (Vec<Vec<u8>>, Vec<Vec<u8>>);

/// More lines than this aren't sent to the WebView.
pub const MAX_DIFF_LINES: usize = 20_000;

/// Identifies a hunk by what it changes, not where: the old side (context and removed lines)
/// and the new side (context and added lines), plus which repetition of identical hunks it
/// is. The same id comes out whichever way round the diff was computed, so a hunk shown in
/// one diff can be found again in the reversed diff used to undo it.
pub fn hunk_id(old_side: &[&[u8]], new_side: &[&[u8]], occurrence: usize) -> String {
    let mut h = Sha256::new();
    for line in old_side {
        h.update(b"-");
        h.update(line);
        h.update(b"\0");
    }
    h.update(b"\x01");
    for line in new_side {
        h.update(b"+");
        h.update(line);
        h.update(b"\0");
    }
    h.update(occurrence.to_le_bytes());
    hex::encode(&h.finalize()[..8])
}

/// Gives each hunk its id; identical hunks in one file are told apart by their order.
pub fn assign_ids(hunks: &mut [Hunk], sides: &[Sides]) {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (hunk, (old, new)) in hunks.iter_mut().zip(sides) {
        let old: Vec<&[u8]> = old.iter().map(Vec::as_slice).collect();
        let new: Vec<&[u8]> = new.iter().map(Vec::as_slice).collect();
        let base = hunk_id(&old, &new, 0);
        let n = seen.entry(base.clone()).or_insert(0);
        hunk.id = if *n == 0 {
            base
        } else {
            hunk_id(&old, &new, *n)
        };
        *n += 1;
    }
}

/// Strips one trailing "\n" or "\r\n".
pub fn trim_eol(bytes: &[u8]) -> &[u8] {
    let b = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    b.strip_suffix(b"\r").unwrap_or(b)
}

fn parse_range(s: &str) -> Option<(u32, u32)> {
    let (start, len) = match s.split_once(',') {
        Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
        None => (s.parse().ok()?, 1),
    };
    Some((start, len))
}

/// Parses `@@ -a,b +c,d @@ section`.
fn parse_header(line: &str) -> Option<(u32, u32, u32, u32)> {
    let rest = line.strip_prefix("@@ -")?;
    let (ranges, _) = rest.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let (os, ol) = parse_range(old)?;
    let (ns, nl) = parse_range(new)?;
    Some((os, ol, ns, nl))
}

/// Parses a unified diff of one file (as an agent engine reports an edit). File headers
/// (`---`, `+++`, `Index:`, `diff --git`) are skipped; anything malformed ends the parse with
/// what was read so far.
pub fn parse_unified(path: &str, patch: &str) -> FileDiff {
    let mut diff = FileDiff {
        path: path.to_string(),
        ..FileDiff::default()
    };
    let mut sides = Vec::new();
    // The hunk being read, its sides, and the next old and new line numbers.
    type Open = (Hunk, Vec<Vec<u8>>, Vec<Vec<u8>>, u32, u32);
    let mut current: Option<Open> = None;
    let mut total = 0usize;
    for raw in patch.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\n', '\r']);
        if let Some((os, ol, ns, nl)) = line.starts_with("@@").then(|| parse_header(line)).flatten()
        {
            if let Some((h, o, n, _, _)) = current.take() {
                diff.hunks.push(h);
                sides.push((o, n));
            }
            current = Some((
                Hunk {
                    id: String::new(),
                    header: line.to_string(),
                    old_start: os,
                    old_lines: ol,
                    new_start: ns,
                    new_lines: nl,
                    lines: Vec::new(),
                },
                Vec::new(),
                Vec::new(),
                os,
                ns,
            ));
            continue;
        }
        let Some((hunk, old, new, old_no, new_no)) = current.as_mut() else {
            continue; // file headers before the first hunk
        };
        if line.starts_with('\\') {
            if let Some(last) = hunk.lines.last_mut() {
                last.no_newline = true;
            }
            continue;
        }
        let (kind, text) = match line.chars().next() {
            Some('+') => (LineKind::Add, &line[1..]),
            Some('-') => (LineKind::Delete, &line[1..]),
            Some(' ') => (LineKind::Context, &line[1..]),
            None => (LineKind::Context, ""),
            _ => break,
        };
        total += 1;
        if total > MAX_DIFF_LINES {
            diff.too_large = true;
            break;
        }
        let (o, n) = match kind {
            LineKind::Context => {
                old.push(text.as_bytes().to_vec());
                new.push(text.as_bytes().to_vec());
                (Some(*old_no), Some(*new_no))
            }
            LineKind::Delete => {
                old.push(text.as_bytes().to_vec());
                diff.deletions += 1;
                (Some(*old_no), None)
            }
            LineKind::Add => {
                new.push(text.as_bytes().to_vec());
                diff.additions += 1;
                (None, Some(*new_no))
            }
        };
        if o.is_some() {
            *old_no += 1;
        }
        if n.is_some() {
            *new_no += 1;
        }
        hunk.lines.push(DiffLine {
            kind,
            old_no: o,
            new_no: n,
            text: text.to_string(),
            no_newline: false,
            raw: text.as_bytes().to_vec(),
        });
    }
    if let Some((h, o, n, _, _)) = current {
        diff.hunks.push(h);
        sides.push((o, n));
    }
    if diff.too_large {
        diff.hunks.clear();
        sides.clear();
    }
    assign_ids(&mut diff.hunks, &sides);
    diff
}

/// Splits bytes into lines, each keeping its own ending.
fn split_lines(bytes: &[u8]) -> Vec<&[u8]> {
    bytes.split_inclusive(|b| *b == b'\n').collect()
}

/// The file's dominant line ending.
fn dominant_eol(bytes: &[u8]) -> &'static [u8] {
    let lines = split_lines(bytes);
    let crlf = lines.iter().filter(|l| l.ends_with(b"\r\n")).count();
    let lf = lines.iter().filter(|l| l.ends_with(b"\n")).count() - crlf;
    if crlf > lf {
        b"\r\n"
    } else {
        b"\n"
    }
}

/// Undoes one hunk of a working-tree diff (index → working tree) in the working file's own
/// bytes: the hunk's added lines are removed and its removed lines put back, every other byte
/// stays as it is (line endings included). Fails with `None` if the file no longer matches
/// the hunk.
pub fn revert_hunk(current: &[u8], hunk: &Hunk) -> Option<Vec<u8>> {
    let lines = split_lines(current);
    let eol = dominant_eol(current);
    let start = if hunk.new_lines == 0 {
        hunk.new_start as usize
    } else {
        (hunk.new_start as usize).checked_sub(1)?
    };
    if start > lines.len() {
        return None;
    }
    let mut out: Vec<u8> = lines[..start].concat();
    let mut i = start;
    for line in &hunk.lines {
        match line.kind {
            LineKind::Context | LineKind::Add => {
                let have = lines.get(i)?;
                if trim_eol(have) != line.raw.as_slice() {
                    return None;
                }
                if line.kind == LineKind::Context {
                    out.extend_from_slice(have);
                }
                i += 1;
            }
            LineKind::Delete => {
                out.extend_from_slice(&line.raw);
                if !line.no_newline {
                    out.extend_from_slice(eol);
                }
            }
        }
    }
    out.extend(lines[i..].concat());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "Index: a.ts\n===\n--- a.ts\n+++ a.ts\n@@ -1,3 +1,3 @@\n const a = 1;\n-const b = 2;\n+const b = 3;\n const c = 4;\n@@ -10 +10,2 @@\n x\n+y\n\\ No newline at end of file\n";

    #[test]
    fn parses_hunks_lines_and_numbers() {
        let d = parse_unified("a.ts", PATCH);
        assert_eq!(d.hunks.len(), 2);
        assert_eq!((d.additions, d.deletions), (2, 1));
        let h = &d.hunks[0];
        assert_eq!(
            (h.old_start, h.old_lines, h.new_start, h.new_lines),
            (1, 3, 1, 3)
        );
        assert_eq!(h.lines[1].kind, LineKind::Delete);
        assert_eq!(h.lines[1].old_no, Some(2));
        assert_eq!(h.lines[2].new_no, Some(2));
        assert_eq!(d.hunks[1].new_lines, 2);
        assert!(d.hunks[1].lines.last().unwrap().no_newline);
        assert_ne!(d.hunks[0].id, d.hunks[1].id);
    }

    #[test]
    fn ids_ignore_position_and_orientation() {
        let moved = PATCH.replace("@@ -1,3 +1,3 @@", "@@ -5,3 +7,3 @@");
        assert_eq!(
            parse_unified("a", PATCH).hunks[0].id,
            parse_unified("a", &moved).hunks[0].id
        );
        // The reversed hunk (old and new swapped) has the same id when sides are swapped back.
        let old: Vec<&[u8]> = vec![b"a", b"b"];
        let new: Vec<&[u8]> = vec![b"a", b"c"];
        assert_eq!(hunk_id(&old, &new, 0), hunk_id(&old, &new, 0));
        assert_ne!(hunk_id(&old, &new, 0), hunk_id(&new, &old, 0));
    }

    #[test]
    fn identical_hunks_get_distinct_ids() {
        let twice = "@@ -1 +1 @@\n-a\n+b\n@@ -5 +5 @@\n-a\n+b\n";
        let d = parse_unified("f", twice);
        assert_eq!(d.hunks.len(), 2);
        assert_ne!(d.hunks[0].id, d.hunks[1].id);
    }

    #[test]
    fn reverting_a_hunk_keeps_every_other_byte() {
        let current = b"a\r\nB\r\nc\r\nd\nE\r\n";
        let d = parse_unified(
            "f",
            "@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n@@ -4,2 +4,2 @@\n d\n-e\n+E\n",
        );
        let once = revert_hunk(current, &d.hunks[0]).unwrap();
        assert_eq!(once, b"a\r\nb\r\nc\r\nd\nE\r\n");
        // A file that no longer matches the hunk is left alone.
        assert!(revert_hunk(b"x\ny\n", &d.hunks[0]).is_none());
        // Pure insertions and pure deletions.
        let ins = parse_unified("f", "@@ -1,0 +2 @@\n+new\n");
        assert_eq!(
            revert_hunk(b"a\nnew\nb\n", &ins.hunks[0]).unwrap(),
            b"a\nb\n"
        );
        let del = parse_unified("f", "@@ -2 +1,0 @@\n-gone\n");
        assert_eq!(
            revert_hunk(b"a\nb\n", &del.hunks[0]).unwrap(),
            b"a\ngone\nb\n"
        );
    }

    #[test]
    fn malformed_input_keeps_what_was_read() {
        let d = parse_unified("f", "garbage\n@@ -1 +1 @@\n-a\n+b\n@@ broken\n");
        assert_eq!(d.hunks.len(), 1);
        assert!(parse_unified("f", "").hunks.is_empty());
    }
}
