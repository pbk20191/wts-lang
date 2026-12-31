//! The source text, and the refusals that name a place in it.

use std::path::{Component, Path, PathBuf};

use oxc_span::Span;

/// `../other/a.ts`: the way from the working folder.
pub fn from_here(file: &Path) -> String {
    let here = crate::setting::folder().unwrap_or_default();
    let common = here.components().zip(file.components()).take_while(|(a, b)| a == b).count();
    let way: PathBuf = if common == 0 { file.to_path_buf() } else { here.components().skip(common).map(|_| Component::ParentDir).chain(file.components().skip(common)).collect() };
    way.to_string_lossy().replace('\\', "/")
}

/// `Err` is the whole message: `file:line:col: what is wrong`.
pub type Res<T> = Result<T, String>;

pub struct Source<'a> {
    /// Each file and where its text begins: several are one text.
    pub files: Vec<(String, usize)>,
    pub text: &'a str,
    /// Where each line ends, found the first time a place is asked for.
    lines: std::cell::OnceCell<Vec<u32>>,
}

impl<'a> Source<'a> {
    pub fn new(files: Vec<(String, usize)>, text: &'a str) -> Source<'a> {
        Source { files, text, lines: std::cell::OnceCell::new() }
    }

    pub fn text_of(&self, span: Span) -> &'a str {
        &self.text[span.start as usize..span.end as usize]
    }

    /// Which file a place is in.
    pub fn file_at(&self, at: Span) -> usize {
        self.files.partition_point(|f| f.1 <= at.start as usize).saturating_sub(1)
    }

    /// `file:line:col`; the column counts UTF-16 units, as TypeScript and the editors do.
    pub fn place(&self, at: Span) -> String {
        let (file, start) = &self.files[self.file_at(at)];
        let at = at.start as usize;
        let lines = self.lines.get_or_init(|| self.text.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i as u32).collect());
        let (before, above) = (lines.partition_point(|&n| (n as usize) < at), lines.partition_point(|&n| (n as usize) < *start));
        let line_start = if before > above { lines[before - 1] as usize + 1 } else { *start };
        let line = before - above + 1;
        let column = self.text[line_start..at].encode_utf16().count() + 1;
        format!("{file}:{line}:{column}")
    }

    /// Where in the text the place at the front of a refusal is (`file:line:col: ..`, as [place] writes it).
    pub fn offset_of(&self, refusal: &str) -> Option<u32> {
        let (place, _) = refusal.split_once(": ")?;
        let mut parts = place.rsplitn(3, ':');
        let (column, line, file) = (parts.next()?.parse::<usize>().ok()?, parts.next()?.parse::<usize>().ok()?, parts.next()?);
        let index = self.files.iter().position(|f| f.0 == file)?;
        let start = self.files[index].1;
        let lines = self.lines.get_or_init(|| self.text.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i as u32).collect());
        let above = lines.partition_point(|&n| (n as usize) < start);
        let line_start = if line <= 1 { start } else { *lines.get(above + line - 2)? as usize + 1 };
        let mut units = 0;
        let at = self.text.get(line_start..)?.char_indices().find(|(_, c)| {
            let here = units + 1 >= column;
            units += c.len_utf16();
            here
        });
        Some(at.map_or(self.text.len(), |(i, _)| line_start + i) as u32)
    }

    /// The line before an instruction that Binaryen makes a source map from: `;;@ file:line:column`, the column from 0.
    /// Binaryen reads the file up to the first colon, so it is written from the working folder, without a drive.
    pub fn mark(&self, at: Span) -> String {
        let (file, line, column) = self.parts(at);
        format!("\n;;@ {}:{line}:{}\n", file.replace(':', ""), column.parse::<usize>().map_or(0, |c| c - 1))
    }

    /// `file:line:col`, the file from the working folder.
    pub fn shown(&self, at: Span) -> String {
        let (file, line, column) = self.parts(at);
        format!("{file}:{line}:{column}")
    }

    fn parts(&self, at: Span) -> (String, String, String) {
        let place = self.place(at);
        let mut parts = place.rsplitn(3, ':').map(String::from);
        let mut next = || parts.next().unwrap_or_default();
        let (column, line, file) = (next(), next(), next());
        (from_here(Path::new(&file)), line, column)
    }

    pub fn fail<T>(&self, at: Span, message: impl AsRef<str>) -> Res<T> {
        Err(format!("{}: {}", self.place(at), message.as_ref()))
    }
}
