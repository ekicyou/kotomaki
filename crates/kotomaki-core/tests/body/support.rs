//! 本文を読んだ結果を決まった文字列に書き出す処理と、期待する結果のファイルと比べる処理。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Display, Write as _};
use std::fs;
use std::path::{Path, PathBuf};

use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
use kotomaki_core::model::{
    AlertKind, Attribute, AttributeScope, Block, BlockId, BlockKind, FixedId, Image, ImagePath,
    Inline, InlineKind, LinkDefinition, MetaValue, Metadata, ParsedFile, ResolvedImagePath,
    Segment, SegmentKind, SourceSpan, SyntaxNote, SyntaxNoteKind, TextSpan, Utf8Failure,
};

const UPDATE_VARIABLE: &str = "KOTOMAKI_UPDATE_GOLDEN";
const SNAPSHOT_SUFFIX: &str = ".snap";

/// 期待する結果のファイルの扱い。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// 比べるだけで、何も書かない。
    Compare,
    /// 読んだ結果で書き直し、対応する入力のないものを消す。
    Update,
}

impl Mode {
    /// 環境変数 `KOTOMAKI_UPDATE_GOLDEN` が `1` のときだけ書き直す。
    pub fn from_environment() -> Self {
        if std::env::var_os(UPDATE_VARIABLE).is_some_and(|value| value == "1") {
            Self::Update
        } else {
            Self::Compare
        }
    }
}

/// 1つの入力を1つの読み方で読む組。
pub struct Case {
    /// 入力のファイルの名前。
    pub input: String,
    /// 入力のバイト列。
    pub bytes: Vec<u8>,
    /// 本文の読み方。
    pub profile: BodyProfile,
    /// 期待する結果のファイルの名前。
    pub snapshot: String,
}

impl Case {
    /// 入力を読む。
    pub fn read(&self) -> ParsedFile {
        read_file(
            FileInput {
                path: &format!("golden/{}", self.input),
                bytes: &self.bytes,
            },
            &ReadOptions {
                profile: self.profile,
            },
        )
    }

    fn render(&self) -> String {
        format!(
            "profile: {}\n{}",
            profile_name(self.profile),
            dump(&self.read())
        )
    }
}

/// 入力と期待する結果を置くフォルダ。
pub fn golden_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/body/golden")
}

/// フォルダのすべての入力。ファイルの名前の順。
///
/// `*.novel.md` は小説、`*.both.md` は技術文書と小説の両方、そのほかの `*.md` は技術文書の設定で読む。
pub fn cases(folder: &Path) -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    for input in file_names(folder) {
        let Some(stem) = input.strip_suffix(".md") else {
            assert!(
                input.ends_with(SNAPSHOT_SUFFIX),
                "{input}: 入力（.md）でも期待する結果（.snap）でもない"
            );
            continue;
        };
        let readings = if stem.ends_with(".both") {
            [BodyProfile::Technical, BodyProfile::Novel]
                .map(|profile| (profile, format!("{stem}.{}", profile_name(profile))))
                .to_vec()
        } else if stem.ends_with(".novel") {
            vec![(BodyProfile::Novel, stem.to_owned())]
        } else {
            vec![(BodyProfile::Technical, stem.to_owned())]
        };
        let bytes = fs::read(folder.join(&input)).unwrap();
        for (profile, name) in readings {
            cases.push(Case {
                input: input.clone(),
                bytes: bytes.clone(),
                profile,
                snapshot: name + SNAPSHOT_SUFFIX,
            });
        }
    }
    assert!(!cases.is_empty(), "{}: 入力がない", folder.display());
    let mut snapshots = BTreeSet::new();
    for case in &cases {
        assert!(
            snapshots.insert(&case.snapshot),
            "{}: 2つの入力の期待する結果が同じ名前になる",
            case.snapshot
        );
    }
    cases
}

fn file_names(folder: &Path) -> BTreeSet<String> {
    fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

/// フォルダのすべての入力を読み、期待する結果と比べる。違いがあれば、すべての違いを行で示す文を返す。
pub fn check(folder: &Path, mode: Mode) -> Result<(), String> {
    let rendered: BTreeMap<String, String> = cases(folder)
        .into_iter()
        .map(|case| {
            let rendered = case.render();
            (case.snapshot, rendered)
        })
        .collect();
    let existing: BTreeSet<String> = file_names(folder)
        .into_iter()
        .filter(|name| name.ends_with(SNAPSHOT_SUFFIX))
        .collect();

    let mut failures = String::new();
    for (name, actual) in &rendered {
        let path = folder.join(name);
        let expected = existing.contains(name).then(|| fs::read(&path).unwrap());
        if expected.as_deref() == Some(actual.as_bytes()) {
            continue;
        }
        if mode == Mode::Update {
            fs::write(&path, actual).unwrap();
            continue;
        }
        let problem = if expected.is_some() {
            "期待する結果と違う（- が期待、+ が結果）"
        } else {
            "期待する結果のファイルがない"
        };
        let expected = expected.unwrap_or_default();
        let shown = difference(&String::from_utf8_lossy(&expected), actual);
        write!(failures, "\n{name}: {problem}\n{shown}").unwrap();
    }
    for name in existing.iter().filter(|name| !rendered.contains_key(*name)) {
        if mode == Mode::Update {
            fs::remove_file(folder.join(name)).unwrap();
        } else {
            writeln!(failures, "\n{name}: 対応する入力がない").unwrap();
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{failures}\n結果が正しければ、{UPDATE_VARIABLE}=1 を付けて実行すると書き直す。"
        ))
    }
}

const CONTEXT_LINES: usize = 3;
const COMPARED_PAIRS_LIMIT: usize = 4_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Same,
    Removed,
    Added,
}

/// 2つの文字列の違いを、前後の行を付けて行ごとに示す。
pub fn difference(expected: &str, actual: &str) -> String {
    let expected: Vec<&str> = expected.split_inclusive('\n').collect();
    let actual: Vec<&str> = actual.split_inclusive('\n').collect();
    let changes = line_changes(&expected, &actual);

    let mut near = vec![false; changes.len()];
    for (at, (change, _)) in changes.iter().enumerate() {
        if *change != Change::Same {
            let end = (at + CONTEXT_LINES + 1).min(changes.len());
            near[at.saturating_sub(CONTEXT_LINES)..end].fill(true);
        }
    }

    let mut shown = String::new();
    let (mut expected_line, mut actual_line) = (1, 1);
    for (at, (change, line)) in changes.iter().enumerate() {
        if near[at] {
            if at == 0 || !near[at - 1] {
                writeln!(
                    shown,
                    "@@ 期待 {expected_line} 行目、結果 {actual_line} 行目"
                )
                .unwrap();
            }
            let mark = match change {
                Change::Same => ' ',
                Change::Removed => '-',
                Change::Added => '+',
            };
            let (body, end) = match line.strip_suffix('\n') {
                Some(body) => (body, ""),
                None => (*line, "（行末に改行がない）"),
            };
            writeln!(shown, "{mark} {}{end}", body.replace('\r', "\\r")).unwrap();
        }
        expected_line += usize::from(*change != Change::Added);
        actual_line += usize::from(*change != Change::Removed);
    }
    shown
}

fn line_changes<'a>(expected: &[&'a str], actual: &[&'a str]) -> Vec<(Change, &'a str)> {
    let head = expected
        .iter()
        .zip(actual)
        .take_while(|(left, right)| left == right)
        .count();
    let tail = expected[head..]
        .iter()
        .rev()
        .zip(actual[head..].iter().rev())
        .take_while(|(left, right)| left == right)
        .count();
    let same =
        |lines: &[&'a str]| -> Vec<_> { lines.iter().map(|line| (Change::Same, *line)).collect() };
    let old = &expected[head..expected.len() - tail];
    let new = &actual[head..actual.len() - tail];

    let mut changes = same(&expected[..head]);
    let (mut i, mut j) = (0, 0);
    // 表の大きさは行数の積になるので、大きく違うときは対応を探さずに全体を示す。
    if old.len().saturating_mul(new.len()) <= COMPARED_PAIRS_LIMIT {
        let width = new.len() + 1;
        let mut common = vec![0_u32; (old.len() + 1) * width];
        for i in (0..old.len()).rev() {
            for j in (0..new.len()).rev() {
                common[i * width + j] = if old[i] == new[j] {
                    common[(i + 1) * width + j + 1] + 1
                } else {
                    common[(i + 1) * width + j].max(common[i * width + j + 1])
                };
            }
        }
        while i < old.len() && j < new.len() {
            if old[i] == new[j] {
                changes.push((Change::Same, old[i]));
                i += 1;
                j += 1;
            } else if common[(i + 1) * width + j] >= common[i * width + j + 1] {
                changes.push((Change::Removed, old[i]));
                i += 1;
            } else {
                changes.push((Change::Added, new[j]));
                j += 1;
            }
        }
    }
    changes.extend(old[i..].iter().map(|line| (Change::Removed, *line)));
    changes.extend(new[j..].iter().map(|line| (Change::Added, *line)));
    changes.extend(same(&expected[expected.len() - tail..]));
    changes
}

/// 読んだ結果のすべての項目を、決まった文字列に書き出す。
pub fn dump(file: &ParsedFile) -> String {
    let mut dump = Dump::new(file.source_text());
    dump.line(0, format_args!("path: {}", quoted(file.path())));
    match file.utf8_failure() {
        None => dump.line(0, "utf8-failure: none"),
        Some(Utf8Failure { valid_up_to }) => {
            dump.line(0, format_args!("utf8-failure: valid-up-to {valid_up_to}"));
        }
    }
    dump.source_text();
    dump.metadata(file.metadata());
    dump.link_definitions(file.link_definitions());
    dump.notes(file.notes());
    dump.blocks(file.roots(), file.blocks());
    dump.finish()
}

/// 書き出しの途中の文字列。ソースの範囲の横に、その範囲の文字を添える。
pub struct Dump<'a> {
    source: &'a str,
    out: String,
}

impl<'a> Dump<'a> {
    /// ソースの全体を渡して始める。
    pub fn new(source: &'a str) -> Self {
        Self {
            source,
            out: String::new(),
        }
    }

    /// 書き出した文字列。
    pub fn finish(self) -> String {
        self.out
    }

    fn line(&mut self, depth: usize, text: impl Display) {
        writeln!(self.out, "{:1$}{text}", "", depth * 2).unwrap();
    }

    fn list_heading(&mut self, name: &str, is_empty: bool) {
        let none = if is_empty { " none" } else { "" };
        self.line(0, format_args!("{name}:{none}"));
    }

    fn span(&self, SourceSpan { start, end }: SourceSpan) -> String {
        slice(self.source, start, end)
    }

    /// ソースの全体。行の頭の位置を添える。
    pub fn source_text(&mut self) {
        let source = self.source;
        self.line(0, format_args!("source-text: {} bytes", source.len()));
        let mut at = 0;
        for line in source.split_inclusive('\n') {
            self.line(1, format_args!("{at}: {}", quoted(line)));
            at += line.len();
        }
    }

    /// メタデータ。
    pub fn metadata(&mut self, metadata: Option<&Metadata>) {
        let Some(Metadata { entries, source }) = metadata else {
            return self.line(0, "metadata: none");
        };
        let span = self.span(*source);
        self.line(0, format_args!("metadata: {span}"));
        self.meta_entries(1, entries);
    }

    fn meta_entries(&mut self, depth: usize, entries: &[(String, MetaValue)]) {
        for (key, value) in entries {
            self.meta_value(depth, &format!("{}:", quoted(key)), value);
        }
    }

    fn meta_value(&mut self, depth: usize, label: &str, value: &MetaValue) {
        match value {
            MetaValue::Null => self.line(depth, format_args!("{label} null")),
            MetaValue::Bool(value) => self.line(depth, format_args!("{label} bool {value}")),
            MetaValue::Integer(value) => self.line(depth, format_args!("{label} integer {value}")),
            MetaValue::Float(value) => self.line(depth, format_args!("{label} float {value:?}")),
            MetaValue::String(value) => {
                self.line(depth, format_args!("{label} string {}", quoted(value)));
            }
            MetaValue::Sequence(values) => {
                let empty = if values.is_empty() { " (empty)" } else { "" };
                self.line(depth, format_args!("{label} sequence{empty}"));
                for value in values {
                    self.meta_value(depth + 1, "-", value);
                }
            }
            MetaValue::Mapping(entries) => {
                let empty = if entries.is_empty() { " (empty)" } else { "" };
                self.line(depth, format_args!("{label} mapping{empty}"));
                self.meta_entries(depth + 1, entries);
            }
        }
    }

    /// 参照リンクの定義の列。
    pub fn link_definitions(&mut self, definitions: &[LinkDefinition]) {
        self.list_heading("link-definitions", definitions.is_empty());
        for LinkDefinition {
            label,
            destination,
            title,
            source,
        } in definitions
        {
            let span = self.span(*source);
            self.line(1, format_args!("{} {span}", quoted(label)));
            self.line(2, format_args!("destination: {}", quoted(destination)));
            self.line(2, format_args!("title: {}", quoted_or_none(title)));
        }
    }

    /// 読み込みの所見の列。
    pub fn notes(&mut self, notes: &[SyntaxNote]) {
        self.list_heading("notes", notes.is_empty());
        for SyntaxNote { kind, source } in notes {
            let (name, field) = match kind {
                SyntaxNoteKind::Emphasis => ("emphasis", None),
                SyntaxNoteKind::Strong => ("strong", None),
                SyntaxNoteKind::Strikethrough => ("strikethrough", None),
                SyntaxNoteKind::ClassSpec => ("class-spec", None),
                SyntaxNoteKind::InstructionAttribute { name } => {
                    ("instruction-attribute", Some(("name", name)))
                }
                SyntaxNoteKind::MalformedAttributes => ("malformed-attributes", None),
                SyntaxNoteKind::SetextHeading => ("setext-heading", None),
                SyntaxNoteKind::IndentedCode => ("indented-code", None),
                SyntaxNoteKind::TrailingSpaceBreak => ("trailing-space-break", None),
                SyntaxNoteKind::UnknownAlert { name } => ("unknown-alert", Some(("name", name))),
                SyntaxNoteKind::UndefinedLinkReference { label } => {
                    ("undefined-link-reference", Some(("label", label)))
                }
                SyntaxNoteKind::FrontMatterInvalid { detail } => {
                    ("front-matter-invalid", Some(("detail", detail)))
                }
                _ => panic!("書き出し方を決めていない所見の種類：{kind:?}"),
            };
            let span = self.span(*source);
            self.line(1, format_args!("{name} {span}"));
            if let Some((field, value)) = field {
                self.line(2, format_args!("{field}: {}", quoted(value)));
            }
        }
    }

    /// ブロックの木。親子は字下げで示すので、番号の列と食い違っていれば panic する。
    pub fn blocks(&mut self, roots: &[BlockId], blocks: &[Block]) {
        self.list_heading("blocks", blocks.is_empty());
        let mut rest: Vec<_> = roots.iter().rev().map(|id| (*id, None, 1)).collect();
        let mut written = 0;
        while let Some((id, expected_parent, depth)) = rest.pop() {
            assert_eq!(
                id.0 as usize, written,
                "親子の番号が、書かれた順に並んでいない"
            );
            let Block {
                kind,
                source,
                parent,
                children,
                text,
            } = &blocks[written];
            assert_eq!(
                *parent, expected_parent,
                "#{}: 親子の番号が食い違っている",
                id.0
            );
            let span = self.span(*source);
            self.line(depth, format_args!("#{} {} {span}", id.0, kind.name()));
            self.block_kind(depth + 1, kind);
            if let Some(text) = text {
                self.logical_text(depth + 1, text.as_str(), text.segments(), text.inlines());
                if text.as_str().is_empty() {
                    let at = text.to_source(TextSpan { start: 0, end: 0 });
                    self.line(depth + 1, format_args!("origin: {}", at[0].start));
                }
            }
            rest.extend(
                children
                    .iter()
                    .rev()
                    .map(|child| (*child, Some(id), depth + 1)),
            );
            written += 1;
        }
        assert_eq!(
            written,
            blocks.len(),
            "親子の番号をたどっても届かないブロックがある"
        );
    }

    fn block_kind(&mut self, depth: usize, kind: &BlockKind) {
        match kind {
            BlockKind::Paragraph
            | BlockKind::BlockQuote
            | BlockKind::Table
            | BlockKind::TableCell
            | BlockKind::ThematicBreak
            | BlockKind::SceneBreak
            | BlockKind::FigureCaption
            | BlockKind::Metadata => {}
            BlockKind::Heading { level, id } => {
                self.line(depth, format_args!("level: {level}"));
                self.fixed_id(depth, id.as_ref());
            }
            BlockKind::Alert { kind } => {
                let name = match kind {
                    AlertKind::Note => "note",
                    AlertKind::Tip => "tip",
                    AlertKind::Important => "important",
                    AlertKind::Warning => "warning",
                    AlertKind::Caution => "caution",
                };
                self.line(depth, format_args!("kind: {name}"));
            }
            BlockKind::List { ordered, tight } => {
                self.line(depth, format_args!("ordered: {ordered}"));
                self.line(depth, format_args!("tight: {tight}"));
            }
            BlockKind::ListItem { task } => match task {
                Some(done) => self.line(depth, format_args!("task: {done}")),
                None => self.line(depth, "task: none"),
            },
            BlockKind::CodeBlock { language, content } => {
                self.line(
                    depth,
                    format_args!("language: {}", quoted_or_none(language)),
                );
                self.line(depth, format_args!("content: {}", quoted(content)));
            }
            BlockKind::TableRow { header } => self.line(depth, format_args!("header: {header}")),
            BlockKind::Figure { image, id } => {
                self.image(depth, image);
                self.fixed_id(depth, id.as_ref());
            }
            BlockKind::Footnote { label } => {
                self.line(depth, format_args!("label: {}", quoted(label)));
            }
            BlockKind::HtmlBlock { content } => {
                self.line(depth, format_args!("content: {}", quoted(content)));
            }
            _ => panic!("書き出し方を決めていないブロックの種類：{}", kind.name()),
        }
    }

    fn fixed_id(&mut self, depth: usize, id: Option<&FixedId>) {
        match id {
            None => self.line(depth, "id: none"),
            Some(FixedId { value, source }) => {
                let span = self.span(*source);
                self.line(depth, format_args!("id: {} {span}", quoted(value)));
            }
        }
    }

    fn image(&mut self, depth: usize, image: &Image) {
        let Image {
            path: ImagePath { raw, resolved },
            alt,
            title,
        } = image;
        let resolved = match resolved {
            ResolvedImagePath::Relative(path) => format!("relative {}", quoted(path)),
            ResolvedImagePath::Url => "url".to_owned(),
            ResolvedImagePath::Absolute => "absolute".to_owned(),
        };
        self.line(depth, format_args!("path: {} -> {resolved}", quoted(raw)));
        self.line(depth, format_args!("alt: {}", quoted(alt)));
        self.line(depth, format_args!("title: {}", quoted_or_none(title)));
    }

    /// 論理テキストと、位置の表の区間と、インライン要素。
    pub fn logical_text(
        &mut self,
        depth: usize,
        text: &str,
        segments: &[Segment],
        inlines: &[Inline],
    ) {
        self.line(depth, format_args!("text: {}", quoted(text)));
        for Segment {
            logical: TextSpan { start, end },
            source,
            kind,
        } in segments
        {
            let name = match kind {
                SegmentKind::Verbatim => "verbatim",
                SegmentKind::Replaced => "replaced",
                SegmentKind::Inserted => "inserted",
            };
            let logical = slice(text, *start, *end);
            let span = self.span(*source);
            self.line(depth, format_args!("segment: {name} {logical} <- {span}"));
        }
        for Inline {
            range: TextSpan { start, end },
            source,
            kind,
        } in inlines
        {
            let name = kind.name();
            let logical = slice(text, *start, *end);
            let span = self.span(*source);
            self.line(depth, format_args!("inline: {name} {logical} <- {span}"));
            self.inline_kind(depth + 1, kind);
        }
    }

    fn inline_kind(&mut self, depth: usize, kind: &InlineKind) {
        match kind {
            InlineKind::Link { destination, title } => {
                self.line(depth, format_args!("destination: {}", quoted(destination)));
                self.line(depth, format_args!("title: {}", quoted_or_none(title)));
            }
            InlineKind::Reference { id, auto_text } => {
                self.line(depth, format_args!("id: {}", quoted(id)));
                self.line(depth, format_args!("auto-text: {auto_text}"));
            }
            InlineKind::Code { content } | InlineKind::RawHtml { content } => {
                self.line(depth, format_args!("content: {}", quoted(content)));
            }
            InlineKind::Image(image) => self.image(depth, image),
            InlineKind::FootnoteRef { label, target } => {
                self.line(depth, format_args!("label: {}", quoted(label)));
                match target {
                    Some(BlockId(target)) => self.line(depth, format_args!("target: #{target}")),
                    None => self.line(depth, "target: none"),
                }
            }
            InlineKind::Anchor { id } => self.line(depth, format_args!("id: {}", quoted(id))),
            InlineKind::LineBreak => {}
            InlineKind::Attributes { scope, entries } => {
                let scope = match scope {
                    AttributeScope::Word => "word",
                    AttributeScope::Place => "place",
                };
                self.line(depth, format_args!("scope: {scope}"));
                for Attribute {
                    name,
                    value,
                    source,
                } in entries
                {
                    let (name, value) = (quoted(name), quoted(value));
                    let span = self.span(*source);
                    self.line(depth, format_args!("entry: {name} = {value} {span}"));
                }
            }
            _ => panic!(
                "書き出し方を決めていないインライン要素の種類：{}",
                kind.name()
            ),
        }
    }
}

fn profile_name(profile: BodyProfile) -> &'static str {
    match profile {
        BodyProfile::Technical => "technical",
        BodyProfile::Novel => "novel",
    }
}

const SLICE_END_CHARS: usize = 30;

fn slice(text: &str, start: usize, end: usize) -> String {
    let Some(found) = text.get(start..end) else {
        panic!(
            "{start}..{end} は、{} バイトの文字列の文字の境界に合わない",
            text.len()
        );
    };
    let length = found.chars().count();
    if length <= SLICE_END_CHARS * 2 {
        return format!("{start}..{end} {}", quoted(found));
    }
    let head: String = found.chars().take(SLICE_END_CHARS).collect();
    let tail: String = found.chars().skip(length - SLICE_END_CHARS).collect();
    format!("{start}..{end} {} … {}", quoted(&head), quoted(&tail))
}

fn quoted_or_none(text: &Option<String>) -> String {
    text.as_deref().map_or("none".to_owned(), quoted)
}

/// 見分けにくい文字を符号位置で書いて、引用符で囲む。
///
/// `str` の `Debug` は、符号位置で書く文字の範囲が Rust の版で変わるので使わない。
fn quoted(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ if is_hard_to_see(c) => write!(out, "\\u{{{:04X}}}", u32::from(c)).unwrap(),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

fn is_hard_to_see(c: char) -> bool {
    c.is_control()
        || (c != ' ' && c.is_whitespace())
        || matches!(
            c,
            '\u{00AD}'
                | '\u{0300}'..='\u{036F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3099}'..='\u{309A}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFFC}'..='\u{FFFD}'
                | '\u{E0100}'..='\u{E01EF}'
        )
}
