//! `rdp-core`: pure domain models, search/filtering, `.rdp` import/export, and JSON persistence.
//! Has zero dependencies on GPUI or OS windowing APIs.

pub mod filter;
pub mod model;
pub mod rdp_file;
pub mod store;

pub use filter::{SidebarFilter, SortField, SortOrder, StatusFilter, filter_and_sort};
pub use model::{
    AppSettings, ConnectionGroup, ConnectionProfile, Density, DisplayMode, HostStatus, LatencyState,
    ResolutionPreset, ThemeMode,
};
pub use rdp_file::{export_rdp, export_rdp_with_size, parse_rdp};
pub use store::{AppStore, StoreError};
