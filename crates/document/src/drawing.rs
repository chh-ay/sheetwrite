//! Where an object is on its sheet, pictures, sparklines and the items of a dashboard.

pub(crate) mod anchor;
pub(crate) mod dashboard_item;
pub(crate) mod emu;
pub(crate) mod images;
pub(crate) mod layer;
pub(crate) mod picture;
pub(crate) mod sha256;
pub(crate) mod sparkline;

pub use anchor::Anchor;
pub use anchor::AnchorAtCell;
pub use anchor::AnchorAtPosition;
pub use anchor::Corner;
pub use anchor::Size;
pub use anchor::Span;
pub use dashboard_item::DashboardBox;
pub use dashboard_item::DashboardContent;
pub use dashboard_item::DashboardItem;
pub use dashboard_item::DashboardMeasure;
pub use dashboard_item::DashboardSlicer;
pub use emu::Emu;
pub use images::Image;
pub use images::ImageFormat;
pub use images::ImageId;
pub use images::ImageRefusal;
pub use images::Images;
pub use layer::Layer;
pub use picture::AltText;
pub use picture::Picture;
pub use sparkline::AxisEnd;
pub use sparkline::EmptyCells;
pub use sparkline::Sparkline;
pub use sparkline::SparklineColors;
pub use sparkline::SparklineGroup;
pub use sparkline::SparklineType;
pub use sparkline::Sparklines;
