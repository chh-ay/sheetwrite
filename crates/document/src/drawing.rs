//! Where an object is on its sheet, pictures, sparklines and the items of a dashboard.

pub(crate) mod anchor;
pub(crate) mod dashboard_item;
pub(crate) mod emu;
pub(crate) mod images;
pub(crate) mod layer;
pub(crate) mod picture;
pub(crate) mod sha256;
pub(crate) mod sparkline;

pub use anchor::{Anchor, AnchorAtCell, AnchorAtPosition, Corner, Size, Span};
pub use dashboard_item::{
    DashboardBox, DashboardContent, DashboardItem, DashboardMeasure, DashboardSlicer,
};
pub use emu::Emu;
pub use images::{Image, ImageFormat, ImageId, ImageRefusal, Images};
pub use layer::Layer;
pub use picture::{AltText, Picture};
pub use sparkline::{
    AxisEnd, EmptyCells, Sparkline, SparklineColors, SparklineGroup, SparklineType, Sparklines,
};
