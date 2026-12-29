//! Persistent configuration for the desktop GUI.

pub mod profiles;

pub use profiles::{
    BootMode, ChipVariant, Profile, ProfileStore, assets_dir, config_dir, expand_tilde_path,
    profiles_path,
};
