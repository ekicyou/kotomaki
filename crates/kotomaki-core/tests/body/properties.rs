//! 本文を読んだ結果が、どの入力でも満たす性質。

use kotomaki_core::model::{
    Block, BlockId, BlockRef, Document, FileId, LogicalText, ParsedFile, Segment, SegmentKind,
    SourceSpan, TextHit, TextSpan,
};

/// ブロックの範囲の入れ子と、位置の対応の性質を確かめる。成り立たなければ、最初の食い違いを示す文を返す。
pub fn check(file: ParsedFile) -> Result<(), String> {
    ranges_are_nested(&file)?;
    let document = Document::assemble(vec![file]);
    for at in document.blocks() {
        let Block { text, kind, .. } = document.block(at);
        if let Some(text) = text {
            text_is_mapped(&document, at, text)
                .map_err(|problem| format!("#{} {}: {problem}", at.block.0, kind.name()))?;
        }
    }
    Ok(())
}

fn ranges_are_nested(file: &ParsedFile) -> Result<(), String> {
    let source = file.source_text();
    let siblings = |parent: SourceSpan, ids: &[BlockId]| {
        let mut previous = parent.start;
        for id in ids {
            let Block {
                source: found,
                kind,
                ..
            } = file.block(*id);
            let name = format!("#{} {} {found:?}", id.0, kind.name());
            if source.get(found.start..found.end).is_none() {
                return Err(format!("{name}: 文字の境界に合わない"));
            }
            if found.start < previous {
                return Err(format!(
                    "{name}: 前の兄弟か親の始め {previous} より前に始まる"
                ));
            }
            if found.end > parent.end {
                return Err(format!(
                    "{name}: 親の終わり {} より後ろで終わる",
                    parent.end
                ));
            }
            previous = found.end;
        }
        Ok(())
    };
    let whole = SourceSpan {
        start: 0,
        end: source.len(),
    };
    siblings(whole, file.roots())?;
    file.blocks()
        .iter()
        .try_for_each(|block| siblings(block.source, &block.children))
}

fn text_is_mapped(document: &Document, at: BlockRef, text: &LogicalText) -> Result<(), String> {
    let source = document.file(at.file).source_text();
    let logical = text.as_str();

    let mut covered = 0;
    for segment in text.segments() {
        let Segment {
            logical: TextSpan { start, end },
            source: written,
            kind,
        } = *segment;
        if start != covered || start >= end {
            return Err(format!("{segment:?}: 区間が {covered} から続いていない"));
        }
        covered = end;
        let cut = logical.get(start..end);
        let written = source.get(written.start..written.end);
        if cut.is_none() || written.is_none() {
            return Err(format!("{segment:?}: 文字の境界に合わない"));
        }
        if kind == SegmentKind::Verbatim && cut != written {
            return Err(format!(
                "{segment:?}: {cut:?} とソースの {written:?} が違う"
            ));
        }
    }
    if covered != logical.len() {
        return Err(format!(
            "区間が {covered} までで、論理テキストは {} バイトある",
            logical.len()
        ));
    }

    let mut segments = text.segments().iter().peekable();
    for (start, c) in logical.char_indices() {
        let end = start + c.len_utf8();
        while segments
            .next_if(|segment| segment.logical.end <= start)
            .is_some()
        {}
        let segment = segments.peek().ok_or("文字を覆う区間がない")?;
        let spans = text.to_source(TextSpan { start, end });
        if spans.is_empty() || spans.iter().any(|span| span.start >= span.end) {
            return Err(format!(
                "{start}..{end} {c:?}: 空でないソースの範囲がない {spans:?}"
            ));
        }
        for offset in spans.iter().flat_map(|span| [span.start, span.end - 1]) {
            let hit = document.locate_source(FileId(0), offset);
            let returned = hit.is_some_and(|hit| {
                hit.at == at
                    && match hit.text {
                        Some(TextHit::Inside { offset }) => match segment.kind {
                            SegmentKind::Verbatim => (start..end).contains(&offset),
                            _ => offset == segment.logical.start,
                        },
                        _ => false,
                    }
            });
            if !returned {
                return Err(format!(
                    "{start}..{end} {c:?}: ソースの {offset} から戻らない {hit:?}"
                ));
            }
        }
    }
    Ok(())
}
