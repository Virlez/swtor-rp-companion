#[cfg(feature = "server")]
pub mod api;
#[cfg(feature = "desktop")]
pub mod calibration;
#[cfg(feature = "server")]
pub mod community;
#[cfg(feature = "desktop")]
pub mod desktop;
#[cfg(feature = "dice")]
pub mod dice;
#[cfg(feature = "desktop")]
mod dice_ui;
#[cfg(feature = "server")]
pub mod discord;
#[cfg(feature = "desktop")]
mod event_notes;
pub mod model;
pub mod notebook;
#[cfg(feature = "server")]
pub mod oauth;
#[cfg(feature = "desktop")]
mod oauth_client;
#[cfg(feature = "desktop")]
pub mod ocr;
#[cfg(feature = "desktop")]
mod room_ui;
#[cfg(feature = "dice")]
pub mod rooms;
#[cfg(feature = "server")]
mod rooms_api;
pub mod store;
#[cfg(feature = "desktop")]
pub mod theme;
#[cfg(feature = "desktop")]
mod updates;
#[cfg(all(feature = "desktop", any(windows, test)))]
mod window_state;
