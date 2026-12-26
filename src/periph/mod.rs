//! Stage-1 SC6531E / itel i2163 peripheral models.

pub mod adi;
pub mod aon_apb;
pub mod clocks;
pub mod display;
pub mod keypad;
pub mod pinmux;
pub mod sdio;
pub mod smc;
pub mod timer;
pub mod usb;
pub mod zip;

pub use adi::Adi;
pub use aon_apb::AonApb;
pub use clocks::{AhbClks, CgaClks};
pub use display::{Display, FB_HEIGHT, FB_WIDTH, Gc9106, Lcdc, Lcm, PanelLayout};
pub use keypad::{Keypad, key_code};
pub use pinmux::Pinmux;
pub use sdio::Sdio;
pub use smc::Smc;
pub use timer::AonTimer;
pub use usb::UsbUdc;
pub use zip::{ZipAction, ZipDec, sprd_lzma_decompress};
