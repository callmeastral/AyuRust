mod app;
pub mod emoji;
mod home;
pub mod icons;
pub mod launch;
mod lock;
mod login;
pub mod theme;
pub mod widgets;
pub use app::AyuApp;

#[cfg(target_os = "windows")]
mod tray;
