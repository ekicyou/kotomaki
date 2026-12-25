//! 区分 layout の報告の種別。

use crate::report::Code;

pub(crate) const CONFIG_SYNTAX: Code = Code::new("layout/config-syntax");
pub(crate) const CONFIG_NOT_UTF8: Code = Code::new("layout/config-not-utf8");
pub(crate) const CONFIG_TYPE: Code = Code::new("layout/config-type");
pub(crate) const CONFIG_VALUE: Code = Code::new("layout/config-value");
pub(crate) const CONFIG_UNKNOWN_KEY: Code = Code::new("layout/config-unknown-key");
pub(crate) const EDITION_PATH_ABSOLUTE: Code = Code::new("layout/edition-path-absolute");
pub(crate) const EDITION_FILE_MISSING: Code = Code::new("layout/edition-file-missing");
pub(crate) const NESTED_PROJECT: Code = Code::new("layout/nested-project");
pub(crate) const UNREADABLE_FOLDER: Code = Code::new("layout/unreadable-folder");
pub(crate) const NOT_NFC: Code = Code::new("layout/not-nfc");
pub(crate) const CASE_CONFLICT: Code = Code::new("layout/case-conflict");
pub(crate) const MISNAMED_FILE: Code = Code::new("layout/misnamed-file");
pub(crate) const NOT_UNICODE: Code = Code::new("layout/not-unicode");
pub(crate) const LINK: Code = Code::new("layout/link");
pub(crate) const UNEVEN_DIGITS: Code = Code::new("layout/uneven-digits");

#[cfg(test)]
const ALL: [Code; 15] = [
    CONFIG_SYNTAX,
    CONFIG_NOT_UTF8,
    CONFIG_TYPE,
    CONFIG_VALUE,
    CONFIG_UNKNOWN_KEY,
    EDITION_PATH_ABSOLUTE,
    EDITION_FILE_MISSING,
    NESTED_PROJECT,
    UNREADABLE_FOLDER,
    NOT_NFC,
    CASE_CONFLICT,
    MISNAMED_FILE,
    NOT_UNICODE,
    LINK,
    UNEVEN_DIGITS,
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn codes_are_distinct_layout_codes() {
        let distinct: HashSet<&str> = ALL.iter().map(Code::as_str).collect();
        assert_eq!(distinct.len(), 15);
        for code in distinct {
            assert!(code.starts_with("layout/"), "{code}");
        }
    }
}
