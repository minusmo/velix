//! The editor behind the `velix` binary. It is a library so that the integration tests in
//! `tests/` can drive the same `App` and `ui::draw` that the binary runs.

pub mod app;
pub mod clipboard;
pub mod config;
pub mod explorer;
pub mod picker;
pub mod theme;
pub mod ui;
pub mod updater;
