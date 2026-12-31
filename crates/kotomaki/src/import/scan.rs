//! 本文の1行を、文字とルビと注記に分ける。

use std::ops::Range;

use super::notes::{self, Note};
use super::{accent, jis};

/// 1行を読んだ結果。
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) cells: Vec<Cell>,
    /// `source` の終わりの順に並ぶ。
    pub(crate) events: Vec<Event>,
}

/// 置き換えた後の1文字。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cell {
    pub(crate) c: char,
    pub(crate) class: CharClass,
}

/// ルビの範囲を決めるための文字種。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CharClass {
    /// 漢字。
    Kanji,
    /// ひらがな。
    Hiragana,
    /// カタカナ。
    Katakana,
    /// アルファベット。
    Alphabet,
    /// 記号や数字など、どの文字種でもないもの。
    Other,
}

/// 行の中の記号や注記の出現。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Event {
    /// 出現より前にある `cells` の数。外字の文字は、この番号から始まる。
    pub(crate) at: usize,
    /// 元の行での、文字の番号の範囲。
    pub(crate) source: Range<usize>,
    /// アクセント分解の括弧の中にあるか。
    pub(crate) in_accent: bool,
    /// ルビの読みの中にあるか。次にある `Ruby` の読みで、`at` はそのルビと同じになる。
    pub(crate) in_reading: bool,
    pub(crate) kind: EventKind,
}

/// 出現の種類。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum EventKind {
    /// ルビの始まりの `｜`。後ろにルビのない `｜` は、出現にせず文字として残す。
    Bar,
    /// ルビ。`reading` は、置き換えて注記を除いた読み。
    Ruby { reading: String },
    /// アクセント分解の括弧の組。中の文字は `cells` の `from` から始まる。読みの中の組は出現にしない。
    AccentGroup { from: usize },
    /// 外字のほかの注記。
    Note(Note),
    /// 外字の注記。`known` は文字が決まったか。
    Gaiji { known: bool },
    /// 閉じていない `［＃` か `《` から行の終わりまで。中は書いたまま `cells` に入る。
    Unclosed,
}

/// 1行を読む。`accent` は、アクセント分解の括弧の中とみなして読むか（括弧の中の注記が引用した文字列に使う）。
pub(crate) fn scan(line: &[char], accent: bool) -> Line {
    let mut out = Line::default();
    let mut group: Option<Group> = None;
    let (line, unclosed) = line.split_at(closed_len(line));
    let mut i = 0;
    while let Some(&c) = line.get(i) {
        let rest = &line[i..];
        let in_accent = accent || group.is_some();
        let event = |at, source, kind| Event {
            at,
            source,
            in_accent,
            in_reading: false,
            kind,
        };
        if c == '※'
            && let Some(len) = note_len(&rest[1..])
        {
            let at = out.cells.len();
            let source = i..i + 1 + len;
            let note: String = rest[3..len].iter().collect();
            let character = gaiji(&note);
            let text = character.as_deref().unwrap_or("〓");
            text.chars().for_each(|c| out.push(c));
            // 引用で始まる注記は漢字の形の説明で、部首や `〓` になっても漢字の外字である。
            if note.starts_with('「') {
                let others = out.cells[at..]
                    .iter_mut()
                    .filter(|cell| cell.class == CharClass::Other);
                others.for_each(|cell| cell.class = CharClass::Kanji);
            }
            i = source.end;
            let known = character.is_some();
            out.events
                .push(event(at, source, EventKind::Gaiji { known }));
        } else if let Some(len) = note_len(rest) {
            let note: String = rest[2..len - 1].iter().collect();
            let kind = EventKind::Note(notes::parse_note(&note));
            out.events.push(event(out.cells.len(), i..i + len, kind));
            i += len;
        } else if let Some(len) = ruby_len(rest) {
            let at = out.cells.len();
            let reading = scan(&rest[1..len - 1], in_accent);
            let events = reading.events.into_iter();
            out.events.extend(
                events
                    .filter(|event| !matches!(event.kind, EventKind::AccentGroup { .. }))
                    .map(|event| Event {
                        at,
                        source: i + 1 + event.source.start..i + 1 + event.source.end,
                        in_reading: true,
                        ..event
                    }),
            );
            let reading = reading.cells.iter().map(|cell| cell.c).collect();
            out.events
                .push(event(at, i..i + len, EventKind::Ruby { reading }));
            i += len;
        } else if c == '｜' && has_ruby(&rest[1..]) {
            out.events
                .push(event(out.cells.len(), i..i + 1, EventKind::Bar));
            i += 1;
        } else if in_accent && let Some((letter, len)) = accent::compose(rest) {
            out.push(letter);
            i += len;
        } else if rest.starts_with(&['／', '＼']) {
            out.push('〳');
            out.push('〵');
            i += 2;
        } else if rest.starts_with(&['／', '″', '＼']) {
            out.push('〴');
            out.push('〵');
            i += 3;
        } else if c == '〔'
            && !in_accent
            && let Some(len) = accent_group_len(rest)
        {
            group = Some(Group {
                source: i..i + len,
                from: out.cells.len(),
            });
            i += 1;
        } else if let Some(Group { source, from }) = group.take_if(|g| g.source.end == i + 1) {
            out.events.push(Event {
                in_accent: false,
                ..event(out.cells.len(), source, EventKind::AccentGroup { from })
            });
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    if !unclosed.is_empty() {
        out.events.push(Event {
            at: out.cells.len(),
            source: i..i + unclosed.len(),
            in_accent: accent,
            in_reading: false,
            kind: EventKind::Unclosed,
        });
        unclosed.iter().for_each(|&c| out.push(c));
    }
    out
}

const NOTE_START: [char; 2] = ['［', '＃'];

/// 読んでいるアクセント分解の括弧の組。
struct Group {
    source: Range<usize>,
    from: usize,
}

impl Line {
    fn push(&mut self, c: char) {
        let class = match c {
            // 前の文字に付く符号と異体字の選択子は、前の文字と合わせて1文字に見える。
            '\u{300}'..='\u{36F}'
            | '\u{3099}'..='\u{309A}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{E0100}'..='\u{E01EF}' => self
                .cells
                .last()
                .map_or(CharClass::Other, |cell| cell.class),
            _ => CharClass::of(c),
        };
        self.cells.push(Cell { c, class });
    }
}

impl CharClass {
    fn of(c: char) -> Self {
        match c {
            '々' | '〆' | '〇' | '〻' | 'ヶ' => Self::Kanji,
            '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{20000}'..='\u{3FFFF}' => Self::Kanji,
            'ぁ'..='ゖ' | 'ゝ'..='ゟ' => Self::Hiragana,
            'ァ'..='ヺ' | 'ー'..='ヿ' | 'ㇰ'..='ㇿ' | 'ｦ'..='ﾟ' => Self::Katakana,
            '〱'..='〵' => Self::Other,
            // ローマ数字も `is_alphabetic` に当てはまる。
            _ if c.is_alphabetic() && !c.is_numeric() => Self::Alphabet,
            _ => Self::Other,
        }
    }
}

/// 先頭が注記なら、その文字の数を返す。閉じていなければ `None`。
fn note_len(chars: &[char]) -> Option<usize> {
    if !chars.starts_with(&NOTE_START) {
        return None;
    }
    let mut depth = 0;
    for (i, c) in chars.iter().enumerate() {
        match c {
            '［' => depth += 1,
            '］' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(i + 1);
        }
    }
    None
}

/// 先頭がルビなら、記号を含む文字の数を返す。読みの中に `《` があれば、先頭の `《` は閉じていないとみなす。
fn ruby_len(chars: &[char]) -> Option<usize> {
    let reading = chars.strip_prefix(&['《'])?;
    outside_notes(reading)
        .find(|(_, c)| matches!(c, '《' | '》'))
        .and_then(|(i, c)| (c == '》').then_some(i + 2))
}

/// `｜` の後ろに、対応するルビがあるか。
fn has_ruby(chars: &[char]) -> bool {
    outside_notes(chars)
        .find(|(_, c)| matches!(c, '｜' | '《'))
        .is_some_and(|(_, c)| c == '《')
}

/// 閉じていない `［＃` か `《` より前の文字の数を返す。
fn closed_len(line: &[char]) -> usize {
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        let len = match rest {
            ['［', '＃', ..] => note_len(rest),
            ['《', ..] => ruby_len(rest),
            _ => Some(1),
        };
        let Some(len) = len else { break };
        i += len;
    }
    i
}

/// 注記の外の文字と、その番号。閉じていない注記で終わる。
fn outside_notes(chars: &[char]) -> impl Iterator<Item = (usize, char)> {
    let mut next = 0;
    std::iter::from_fn(move || {
        while chars.get(next..)?.starts_with(&NOTE_START) {
            next += note_len(&chars[next..])?;
        }
        let i = next;
        next += 1;
        chars.get(i).map(|&c| (i, c))
    })
}

/// `〔` から始まる組に、アクセント分解の書き方があれば、括弧を含む文字の数を返す。
fn accent_group_len(chars: &[char]) -> Option<usize> {
    let mut found = false;
    let mut in_reading = false;
    for (i, c) in outside_notes(chars).skip(1) {
        match c {
            '〔' => return None,
            '〕' if !in_reading => return found.then_some(i + 1),
            '《' => in_reading = true,
            '》' => in_reading = false,
            _ => found = found || accent::compose(&chars[i..]).is_some(),
        }
    }
    None
}

/// 外字の注記の中身から、文字を決める。
fn gaiji(note: &str) -> Option<String> {
    // 番号は字形の説明の後ろにあり、説明の引用の中の数字は番号ではない。
    let numbers = note.rsplit_once('」').map_or(note, |(_, tail)| tail);
    numbers
        .split('、')
        .map(str::trim)
        .find_map(|part| code_point(part).or_else(|| kuten(part)))
}

fn code_point(part: &str) -> Option<String> {
    let digits = part.strip_prefix("U+")?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let code = u32::from_str_radix(digits, 16).ok()?;
    let noncharacter = (0xFDD0..=0xFDEF).contains(&code) || code & 0xFFFE == 0xFFFE;
    char::from_u32(code)
        .filter(|c| !noncharacter && !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}'))
        .map(String::from)
}

fn kuten(part: &str) -> Option<String> {
    let code = part
        .rsplit(|c: char| !c.is_ascii_digit() && c != '-')
        .next()?;
    let mut numbers = code.split('-').map(|number| number.parse().ok());
    let (plane, row, cell) = (numbers.next()??, numbers.next()??, numbers.next()??);
    if numbers.next().is_some() {
        return None;
    }
    jis::lookup(plane, row, cell).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::CharClass::*;
    use super::*;

    fn read(text: &str) -> Line {
        scan(&text.chars().collect::<Vec<_>>(), false)
    }

    fn text(line: &Line) -> String {
        line.cells.iter().map(|cell| cell.c).collect()
    }

    fn classes(text: &str) -> Vec<CharClass> {
        read(text).cells.iter().map(|cell| cell.class).collect()
    }

    fn assert_text(source: &str, expected: &str) {
        assert_eq!(text(&read(source)), expected, "{source}");
    }

    fn ruby(reading: &str) -> EventKind {
        EventKind::Ruby {
            reading: reading.to_owned(),
        }
    }

    fn note(text: &str) -> EventKind {
        EventKind::Note(notes::parse_note(text))
    }

    /// 出現は、前にある文字の数、元の書き方、種類で比べる。
    #[track_caller]
    fn assert_events(source: &str, expected: &str, events: &[(usize, &str, EventKind)]) -> Line {
        let line = read(source);
        assert_eq!(text(&line), expected, "{source}");
        let chars: Vec<char> = source.chars().collect();
        let originals: Vec<String> = line
            .events
            .iter()
            .map(|event| chars[event.source.clone()].iter().collect())
            .collect();
        let actual: Vec<_> = line
            .events
            .iter()
            .zip(&originals)
            .map(|(event, original)| (event.at, original.as_str(), &event.kind))
            .collect();
        let events: Vec<_> = events
            .iter()
            .map(|(at, text, kind)| (*at, *text, kind))
            .collect();
        assert_eq!(actual, events, "{source}");
        line
    }

    /// 外字の注記を1つ読み、文字と、決まったかを返す。
    fn gaiji_of(note: &str) -> (String, bool) {
        let source = format!("前※［＃{note}］後");
        let line = read(&source);
        let [event] = &line.events[..] else {
            panic!("{source}: {:?}", line.events);
        };
        assert_eq!(event.at, 1, "{source}");
        assert_eq!(event.source, 1..source.chars().count() - 1, "{source}");
        assert!(!event.in_accent && !event.in_reading, "{source}");
        let EventKind::Gaiji { known } = event.kind else {
            panic!("{source}: {event:?}");
        };
        let text = text(&line);
        let character = text.strip_prefix('前').and_then(|t| t.strip_suffix('後'));
        (character.unwrap().to_owned(), known)
    }

    #[test]
    fn gaiji_with_a_kuten_or_code_point_is_replaced() {
        for (note, expected) in [
            ("「てへん＋劣」、第3水準1-84-77", "\u{6318}"),
            (
                "「插」でつくりの縦棒が下に突き抜けている、第4水準2-13-28",
                "\u{63F7}",
            ),
            ("二の字点、1-2-22", "〻"),
            ("小書き片仮名ト、1-6-81", "ㇳ"),
            ("ローマ数字1、1-13-21", "Ⅰ"),
            ("「口＋世」、U+546D、123-4", "\u{546D}"),
            ("「口＋世」、U+546d", "\u{546D}"),
            ("「土へん＋竒」、U+2A6B2、上-3", "\u{2A6B2}"),
        ] {
            assert_eq!(gaiji_of(note), (expected.to_owned(), true), "{note}");
        }
    }

    #[test]
    fn gaiji_may_have_two_codes() {
        assert_eq!(
            gaiji_of("半濁点付き平仮名か、1-4-87"),
            ("\u{304B}\u{309A}".to_owned(), true)
        );
        assert_eq!(classes("※［＃半濁点付き平仮名か、1-4-87］"), [Hiragana; 2]);
        assert_eq!(
            classes("※［＃重アクセント付きOPEN O、1-11-40］"),
            [Alphabet; 2]
        );
    }

    #[test]
    fn gaiji_without_a_character_becomes_a_geta() {
        for note in [
            "「てへん＋毟」、112-7",
            "小書き平仮名ん、183-7",
            "感嘆符三つ、626-10",
            "「土へん＋竒」、123-上-5",
            "「1-2-22」に似た字、12-3",
            "「甲、U+546D、乙」、12-3",
            "甲、2-2-1",
            "甲、3-1-1",
            "甲、1-2-3-4",
            "甲、1-99999999999999999999999-1",
            "甲、U+",
            "甲、U++546D",
            "甲、U+0",
            "甲、U+85",
            "甲、U+2028",
            "甲、U+2029",
            "甲、U+D800",
            "甲、U+FDD0",
            "甲、U+1FFFF",
            "甲、U+110000",
            "甲、U+FFFFFFFFFF",
            "",
        ] {
            assert_eq!(gaiji_of(note), ("〓".to_owned(), false), "{note}");
        }
    }

    #[test]
    fn gaiji_described_by_a_quotation_is_kanji() {
        assert_eq!(classes("※［＃「てへん＋毟」、112-7］"), [Kanji]);
        assert_eq!(classes("※［＃「しんにょう」、U+2ECC、12-3］"), [Kanji]);
        assert_eq!(classes("※［＃米印、1-2-8］"), [Other]);
        assert_eq!(classes("※［＃感嘆符三つ、626-10］"), [Other]);
        assert_eq!(classes("〓"), [Other]);
    }

    #[test]
    fn replaced_marks_are_not_read_again() {
        assert_text(
            "※［＃米印、1-2-8］［＃傍点］／※［＃逆斜線、1-1-32］",
            "※／＼",
        );
    }

    #[test]
    fn a_reference_mark_without_a_closed_note_stays() {
        for source in ["※印", "※", "※［甲］", "※※"] {
            let line = read(source);
            assert_eq!(text(&line), source);
            assert_eq!(line.events, [], "{source}");
        }
        assert_text("※※［＃二の字点、1-2-22］", "※〻");
    }

    #[test]
    fn a_note_inside_a_note_is_a_part_of_it() {
        let note = "［＃「※［＃二の字点、1-2-22］／＼《》」に傍点］";
        let line = read(&format!("甲{note}乙"));
        assert_eq!(text(&line), "甲乙");
        let inside = "「※［＃二の字点、1-2-22］／＼《》」に傍点";
        assert_eq!(
            line.events,
            [Event {
                at: 1,
                source: 1..1 + note.chars().count(),
                in_accent: false,
                in_reading: false,
                kind: EventKind::Note(notes::parse_note(inside)),
            }]
        );
    }

    #[test]
    fn notes_do_not_decide_an_accent_group() {
        for (source, expected) in [
            ("〔本［＃「e'」は底本では「e」］〕", "〔本〕"),
            ("〔甲［＃「〕e'」に傍点］〕", "〔甲〕"),
        ] {
            let line = read(source);
            assert_eq!(text(&line), expected);
            let [event] = &line.events[..] else {
                panic!("{source}: {:?}", line.events);
            };
            assert!(!event.in_accent, "{source}");
        }
        let line = read("〔e'［＃「e'」に傍点］a`〕");
        assert_eq!(text(&line), "éà");
        assert_eq!((line.events[0].at, line.events[0].in_accent), (1, true));
    }

    #[test]
    fn ruby_and_its_start_are_events() {
        assert_events(
            "この｜武州《ぶしゅう》と折角《せっかく》",
            "この武州と折角",
            &[
                (2, "｜", EventKind::Bar),
                (4, "《ぶしゅう》", ruby("ぶしゅう")),
                (7, "《せっかく》", ruby("せっかく")),
            ],
        );
        assert_events("《》》", "》", &[(0, "《》", ruby(""))]);
    }

    #[test]
    fn a_bar_without_ruby_stays() {
        assert_events("甲｜乙", "甲｜乙", &[]);
        assert_events(
            "｜甲｜乙［＃「《」はママ］丙《へい》｜",
            "｜甲乙丙｜",
            &[
                (2, "｜", EventKind::Bar),
                (3, "［＃「《」はママ］", note("「《」はママ")),
                (4, "《へい》", ruby("へい")),
            ],
        );
    }

    #[test]
    fn readings_are_replaced_and_keep_their_notes_as_events() {
        let source = "甲《い※［＃二の字点、1-2-22］／＼［＃「》」はママ］※［＃「口＋世」、12-3］〔e'〕｜》乙";
        let line = assert_events(
            source,
            "甲乙",
            &[
                (
                    1,
                    "※［＃二の字点、1-2-22］",
                    EventKind::Gaiji { known: true },
                ),
                (1, "［＃「》」はママ］", note("「》」はママ")),
                (
                    1,
                    "※［＃「口＋世」、12-3］",
                    EventKind::Gaiji { known: false },
                ),
                (
                    1,
                    "《い※［＃二の字点、1-2-22］／＼［＃「》」はママ］※［＃「口＋世」、12-3］〔e'〕｜》",
                    ruby("い〻〳〵〓é｜"),
                ),
            ],
        );
        let in_reading: Vec<_> = line.events.iter().map(|event| event.in_reading).collect();
        assert_eq!(in_reading, [true, true, true, false]);
    }

    #[test]
    fn ruby_works_inside_and_after_an_accent_group() {
        let line = assert_events(
            "〔｜e'tude《〕e'［＃ママ］》〕《え》",
            "étude",
            &[
                (0, "｜", EventKind::Bar),
                (5, "［＃ママ］", note("ママ")),
                (5, "《〕e'［＃ママ］》", ruby("〕é")),
                (
                    5,
                    "〔｜e'tude《〕e'［＃ママ］》〕",
                    EventKind::AccentGroup { from: 0 },
                ),
                (5, "《え》", ruby("え")),
            ],
        );
        let in_accent: Vec<_> = line.events.iter().map(|event| event.in_accent).collect();
        assert_eq!(in_accent, [true, true, true, false, false]);
        assert_events("甲《〔e'》〕", "甲〕", &[(1, "《〔e'》", ruby("〔e'"))]);
    }

    #[test]
    fn text_after_an_unclosed_mark_stays_as_written() {
        for (before, before_text, tail) in [
            ("甲／＼", "甲〳〵", "［＃傍点／＼乙《おつ》［＃ママ］"),
            ("甲", "甲", "《こう／＼［＃「》」はママ］｜乙"),
            ("甲", "甲", "《こう［＃ママ》乙"),
            ("甲", "甲", "《こう、乙《おつ》"),
            ("〔e'｜", "〔e'｜", "《え〕"),
            ("〔e'", "〔e'", "［＃ママ〕"),
            ("※", "※", "［＃「口＋世」、U+546D"),
            ("", "", "《"),
        ] {
            assert_events(
                &format!("{before}{tail}"),
                &format!("{before_text}{tail}"),
                &[(before_text.chars().count(), tail, EventKind::Unclosed)],
            );
        }
        assert_events(
            "甲《こう》乙［＃",
            "甲乙［＃",
            &[
                (1, "《こう》", ruby("こう")),
                (2, "［＃", EventKind::Unclosed),
            ],
        );
    }

    #[test]
    fn any_combination_of_marks_keeps_its_text_and_positions() {
        const FRAGMENTS: &[&str] = &[
            "甲",
            "e'",
            "※",
            "［",
            "］",
            "＃",
            "［＃",
            "［＃「甲》〕」に傍点］",
            "※［＃二の字点、1-2-22］",
            "※［＃甲］",
            "《",
            "》",
            "《甲》",
            "｜",
            "〔",
            "〕",
            "／＼",
            "\u{301}",
        ];
        let mut state = 0_u64;
        // SplitMix64。
        let mut below = |limit: usize| {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut mixed = state;
            mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((mixed ^ (mixed >> 31)) % limit as u64) as usize
        };
        for _ in 0..20_000 {
            let count = below(16);
            let source: String = (0..count)
                .map(|_| FRAGMENTS[below(FRAGMENTS.len())])
                .collect();
            let line = read(&source);
            let mut rest: Vec<char> = source.chars().collect();
            let (mut at, mut end) = (0, 0);
            for event in &line.events {
                assert!(event.source.start < event.source.end, "{source}: {event:?}");
                assert!(event.source.end > end, "{source}: {event:?}");
                assert!(event.source.end <= rest.len(), "{source}: {event:?}");
                assert!(event.at >= at, "{source}: {event:?}");
                assert!(event.at <= line.cells.len(), "{source}: {event:?}");
                (at, end) = (event.at, event.source.end);
                match event.kind {
                    EventKind::Unclosed => {}
                    EventKind::AccentGroup { from } => {
                        assert!(from <= at, "{source}: {event:?}");
                        rest[event.source.start] = ' ';
                        rest[end - 1] = ' ';
                    }
                    _ => rest[event.source.clone()].fill(' '),
                }
            }
            for mark in "甲［］＃《》｜〔〕".chars() {
                assert_eq!(
                    line.cells.iter().filter(|cell| cell.c == mark).count(),
                    rest.iter().filter(|&&c| c == mark).count(),
                    "{source}: {mark}"
                );
            }
        }
    }

    #[test]
    fn kunojiten_becomes_two_characters() {
        assert_text("いよ／＼、しみ／″＼と", "いよ〳〵、しみ〴〵と");
        assert_text("甲／乙＼／″", "甲／乙＼／″");
        assert_eq!(classes("／＼／″＼"), [Other; 4]);
    }

    #[test]
    fn accent_group_loses_its_brackets() {
        let line = read("の 〔e'tiquette〕 も");
        assert_eq!(text(&line), "の étiquette も");
        assert_eq!(
            line.events,
            [Event {
                at: 11,
                source: 2..14,
                in_accent: false,
                in_reading: false,
                kind: EventKind::AccentGroup { from: 2 },
            }]
        );
        assert_eq!(line.cells[2..11], read("étiquette").cells);
        assert!(line.cells[2..11].iter().all(|cell| cell.class == Alphabet));
    }

    #[test]
    fn apostrophes_in_an_accent_group_stay() {
        assert_text(
            "〔La pense'e doit remplir toute l'existence.〕",
            "La pensée doit remplir toute l'existence.",
        );
        assert_text("jusqu'〔a`〕", "jusqu'à");
    }

    #[test]
    fn brackets_without_an_accent_stay() {
        for source in [
            "分析」〔本全集第一巻所収〕参照",
            "〔l'eau〕",
            "e' 〔〕",
            "〔e'",
            "e'〕",
        ] {
            let line = read(source);
            assert_eq!(text(&line), source);
            assert_eq!(line.events, [], "{source}");
        }
    }

    #[test]
    fn only_the_innermost_brackets_are_a_group() {
        assert_text("〔二十歳の 〔E'tude〕〕", "〔二十歳の Étude〕");
        assert_text("〔e' 〔a`〕 e'〕〔o^〕", "〔e' à e'〕ô");
    }

    #[test]
    fn gaiji_in_brackets_is_replaced_with_or_without_an_accent() {
        let line = read("〔e'※［＃「〕」、1-2-22］〕");
        assert_eq!(text(&line), "é〻");
        assert_eq!(
            line.events,
            [
                Event {
                    at: 1,
                    source: 3..17,
                    in_accent: true,
                    in_reading: false,
                    kind: EventKind::Gaiji { known: true },
                },
                Event {
                    at: 2,
                    source: 0..18,
                    in_accent: false,
                    in_reading: false,
                    kind: EventKind::AccentGroup { from: 0 },
                },
            ]
        );
        let line = read("〔※［＃二の字点、1-2-22］〕");
        assert_eq!(text(&line), "〔〻〕");
        assert!(!line.events[0].in_accent);
    }

    #[test]
    fn quotation_from_an_accent_group_is_read_without_brackets() {
        let line = scan(&"pense'e／＼".chars().collect::<Vec<_>>(), true);
        assert_eq!(text(&line), "pensée〳〵");
        assert_eq!(line.events, []);
        assert_text("pense'e", "pense'e");
    }

    #[test]
    fn character_classes() {
        for (class, characters) in [
            (Kanji, "亜仝々〆〇ヶ〻㐂\u{F929}\u{20089}"),
            (Hiragana, "ぁんゔゝゞ"),
            (Katakana, "ァンヴヵーヽヾㇳｱｰ"),
            (Alphabet, "AzＡｚéßœΩя"),
            (Other, "・、。0９Ⅲ①〓 　'-！？「〕※\u{0}"),
        ] {
            for c in characters.chars() {
                assert_eq!(classes(&c.to_string()), [class], "{c:?}");
            }
        }
    }

    #[test]
    fn marks_that_follow_a_character_share_its_class() {
        assert_eq!(classes("e\u{301}"), [Alphabet; 2]);
        assert_eq!(classes("葛\u{E0100}"), [Kanji; 2]);
        assert_eq!(classes("\u{301}"), [Other]);
    }
}
