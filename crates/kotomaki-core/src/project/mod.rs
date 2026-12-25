//! プロジェクトの構成：根の判定、設定、本文のファイルの列挙、注釈と CSS の継承。

mod codes;
mod config;
mod edition_layers;
mod inherit;
mod locate;
mod names;
mod scan;

pub use config::{Config, EditionSetting, LayerSetting, ReadingMode};
pub use locate::{LocateError, Location, locate};
pub use scan::Exclusion;
