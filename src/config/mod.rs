//! Persistent configuration for the desktop GUI.

pub mod profiles;

pub use profiles::{
    BootMode, Profile, ProfileStore, assets_dir, config_dir, profiles_path,
};
