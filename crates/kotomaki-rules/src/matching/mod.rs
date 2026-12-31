//! 定義の一覧を本文に当てはめ、領域を返す。

mod attributes;
mod conditions;
mod evaluate;
mod literals;
mod pattern;
mod place;
mod plan;
mod positions;
mod regex;
mod region;
mod search;
mod sentences;
#[cfg(test)]
mod testing;

pub use attributes::{Attribute, AttributeValue};
pub use plan::{Cause, Unevaluated};
pub use region::{BlockMatches, BoundaryDrop, LabelledPart, Region, RegionId};
