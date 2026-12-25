//! 報告：根からの相対パス、位置と範囲、報告の型と並べ方。

mod path;
mod position;

pub use path::ProjectPath;
pub use position::{LineIndex, Position, TextRange};
