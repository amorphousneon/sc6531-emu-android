//! Standalone Spreadtrum/UNISOC SC6531E (itel i2163) emulator.

pub mod bus;
pub mod config;
pub mod cpu;
pub mod periph;
pub mod runtime;
#[cfg(feature = "desktop")]
pub mod ui;
