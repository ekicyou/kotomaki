//! 面区点から文字を引く表。

use std::sync::LazyLock;

const TABLE: &str = include_str!("jisx0213.tsv");

static CELLS: LazyLock<Vec<&str>> =
    LazyLock::new(|| TABLE.lines().flat_map(|line| line.split('\t')).collect());

/// 面・区・点（どれも 1 から数える）の文字を引く。文字は1つか2つの符号からなる。
pub(crate) fn lookup(plane: usize, row: usize, cell: usize) -> Option<&'static str> {
    if !(1..=2).contains(&plane) || !(1..=94).contains(&row) || !(1..=94).contains(&cell) {
        return None;
    }
    let index = ((plane - 1) * 94 + row - 1) * 94 + cell - 1;
    CELLS.get(index).copied().filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_has_188_rows_of_94_cells() {
        assert_eq!(TABLE.lines().count(), 2 * 94);
        assert!(TABLE.lines().all(|line| line.split('\t').count() == 94));
        let characters = TABLE
            .lines()
            .flat_map(|line| line.split('\t'))
            .filter(|cell| !cell.is_empty())
            .count();
        assert_eq!(characters, 11_233);
    }

    #[test]
    fn both_planes_are_read() {
        assert_eq!(lookup(1, 1, 1), Some("\u{3000}"));
        assert_eq!(lookup(1, 16, 1), Some("亜"));
        assert_eq!(lookup(2, 1, 1), Some("\u{20089}"));
        assert_eq!(lookup(2, 94, 86), Some("\u{2A6B2}"));
    }

    #[test]
    fn a_character_may_have_two_codes() {
        assert_eq!(lookup(1, 4, 87), Some("\u{304B}\u{309A}"));
    }

    #[test]
    fn characters_distinct_from_ascii_in_shift_jis() {
        assert_eq!(lookup(1, 1, 17), Some("\u{FFE3}"));
        assert_eq!(lookup(1, 1, 32), Some("\u{FF3C}"));
        assert_eq!(lookup(1, 1, 79), Some("\u{FFE5}"));
        assert_eq!(lookup(1, 2, 18), Some("\u{FF5E}"));
    }

    #[test]
    fn wave_dash_and_minus_sign() {
        assert_eq!(lookup(1, 1, 33), Some("\u{301C}"));
        assert_eq!(lookup(1, 1, 61), Some("\u{2212}"));
    }

    #[test]
    fn points_without_a_character() {
        assert_eq!(lookup(2, 2, 1), None);
        assert_eq!(lookup(2, 94, 94), None);
        for (plane, row, cell) in [
            (0, 1, 1),
            (3, 1, 1),
            (1, 0, 1),
            (1, 95, 1),
            (1, 1, 0),
            (1, 1, 95),
        ] {
            assert_eq!(lookup(plane, row, cell), None, "{plane}-{row}-{cell}");
        }
    }
}
