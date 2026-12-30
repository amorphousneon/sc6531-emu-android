//! Android JNI bridge (`libsc6531_android.so`) for `sc6531e-emu`.
//!
//! Exposes a thin handle-based C/JNI API for `com.sc6531emu.NativeCore`:
//! - Headless worker lifecycle (`nativeCreate`, `nativeDestroy`, `nativeBoot`, `nativeReset`, `nativeSetPaused`)
//! - Live keymap hot-reload (`nativeSetKeymap` -> `WorkerCommand::SetKeymap`)
//! - Multi-touch raw matrix input (`nativeSetRawKey` -> `WorkerCommand::RawKeyEvent`, `nativeReleaseAllKeys`)
//! - Zero-copy direct `ByteBuffer` frame pull (`nativePullFrame`) in Android `Bitmap.Config.ARGB_8888` byte order
//! - Shared Rust keymap preset / JSON export for Compose (`nativeGetBuiltInPresetsJson`, `nativeResolveKeymapJson`)

pub mod jni_abi;

use jni_abi::{
    JBoolean, JByteArray, JClass, JInt, JLong, JLongArray, JObject, JString, JNI_FALSE, JNI_TRUE,
    JniEnv, direct_buffer_mut, get_byte_array_opt, get_string_opt, new_string_utf, set_long_array,
};
use sc6531e_emu::config::{BootMode, ChipVariant, KeymapProfile};
use sc6531e_emu::periph::PanelLayout;
use sc6531e_emu::runtime::{
    BootBytes, FramePacket, WorkerCommand, WorkerStart, spawn_worker_with_wakeup,
};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Stat slots written by [`Java_com_sc6531emu_NativeCore_nativePullFrame`].
pub const STAT_WIDTH: usize = 0;
pub const STAT_HEIGHT: usize = 1;
pub const STAT_FRAME_SEQ: usize = 2;
pub const STAT_PIXEL_SEQ: usize = 3;
pub const STAT_PC: usize = 4;
/// Fixed-point `MIPS * 100`.
pub const STAT_MIPS_X100: usize = 5;
/// Fixed-point `FPS * 100`.
pub const STAT_FPS_X100: usize = 6;
/// `0 = SC6531E`, `1 = SC6531BA/DA`.
pub const STAT_CHIP: usize = 7;
/// Active/last `KPD_KEY_STATUS` byte (`0x08` = empty).
pub const STAT_KEY_CODE: usize = 8;
/// Bit 0 = booted, bit 1 = paused, bit 2 = halted, bit 3 = has error, bit 4 = pixels copied.
pub const STAT_FLAGS: usize = 9;
/// Recommended auto D-pad quarter-turns (`0..=3`).
pub const STAT_AUTO_DPAD: usize = 10;
pub const STAT_COUNT: usize = 11;

pub const FLAG_BOOTED: i64 = 1 << 0;
pub const FLAG_PAUSED: i64 = 1 << 1;
pub const FLAG_HALTED: i64 = 1 << 2;
pub const FLAG_ERROR: i64 = 1 << 3;
pub const FLAG_PIXELS_UPDATED: i64 = 1 << 4;

/// Owned emulator worker session referenced from Kotlin as a `Long` handle.
pub struct EmulatorSession {
    tx: Sender<WorkerCommand>,
    shared: Arc<Mutex<FramePacket>>,
    handle: Option<JoinHandle<()>>,
    last_boot: Option<BootBytes>,
    last_error: Option<String>,
}

impl EmulatorSession {
    pub fn start_idle() -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Mutex::new(FramePacket::default()));
        let handle = spawn_worker_with_wakeup(
            Arc::new(|| {}),
            rx,
            shared.clone(),
            WorkerStart::Idle,
        )
        .map_err(|e| format!("failed to spawn emulator worker: {e}"))?;
        Ok(Self {
            tx,
            shared,
            handle: Some(handle),
            last_boot: None,
            last_error: None,
        })
    }

    pub fn boot(&mut self, req: BootBytes) {
        self.last_boot = Some(req.clone());
        self.last_error = None;
        let _ = self.tx.send(WorkerCommand::ReleaseAllKeys);
        let _ = self.tx.send(WorkerCommand::RebootBytes(req));
    }

    pub fn reset(&mut self) -> Result<(), String> {
        let Some(req) = self.last_boot.clone() else {
            return Err("no profile booted yet".to_string());
        };
        let _ = self.tx.send(WorkerCommand::ReleaseAllKeys);
        let _ = self.tx.send(WorkerCommand::RebootBytes(req));
        Ok(())
    }

    pub fn set_paused(&self, paused: bool) {
        if paused {
            let _ = self.tx.send(WorkerCommand::ReleaseAllKeys);
        }
        let _ = self.tx.send(WorkerCommand::SetPaused(paused));
    }

    pub fn set_panel_layout(&self, mode: i32) {
        let layout = match mode {
            1 => PanelLayout::Portrait128x160,
            2 => PanelLayout::Landscape160x128,
            _ => PanelLayout::Auto,
        };
        let _ = self.tx.send(WorkerCommand::SetPanelLayout(layout));
    }

    pub fn set_raw_key(&self, hw_code: u8, pressed: bool) {
        let _ = self.tx.send(WorkerCommand::RawKeyEvent { hw_code, pressed });
    }

    pub fn release_all_keys(&self) {
        let _ = self.tx.send(WorkerCommand::ReleaseAllKeys);
    }

    pub fn set_keymap(&mut self, spec_or_content: &str, chip: ChipVariant) -> Result<KeymapProfile, String> {
        let km = resolve_keymap_input(spec_or_content, chip)?;
        let _ = self.tx.send(WorkerCommand::SetKeymap(km.clone()));
        Ok(km)
    }

    /// Pull the latest frame into `out_rgba` (only copying pixels when `pixel_seq != last_pixel_seq`).
    /// Note: Android `Bitmap.Config.ARGB_8888` expects RGBA byte order in memory for
    /// `Bitmap.copyPixelsFromBuffer` on little-endian ARM64/ARMv7.
    pub fn pull_frame(&mut self, out_rgba: Option<&mut [u8]>, last_pixel_seq: u64) -> [i64; STAT_COUNT] {
        let g = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        let mut flags = 0i64;
        if g.booted {
            flags |= FLAG_BOOTED;
        }
        if g.paused {
            flags |= FLAG_PAUSED;
        }
        if g.halted {
            flags |= FLAG_HALTED;
        }
        if let Some(err) = &g.error {
            flags |= FLAG_ERROR;
            self.last_error = Some(err.clone());
        } else {
            self.last_error = None;
        }
        let expected_len = g.fb_w.saturating_mul(g.fb_h).saturating_mul(4);
        if let Some(dst) = out_rgba
            && g.pixel_seq != last_pixel_seq
            && g.fb_w > 0
            && g.fb_h > 0
            && g.pixels.len() == expected_len
            && dst.len() >= expected_len
        {
            dst[..expected_len].copy_from_slice(&g.pixels[..expected_len]);
            flags |= FLAG_PIXELS_UPDATED;
        }
        let chip_id = match g.chip {
            ChipVariant::Sc6531e => 0,
            ChipVariant::Sc6531ba => 1,
        };
        [
            g.fb_w as i64,
            g.fb_h as i64,
            g.frame_seq as i64,
            g.pixel_seq as i64,
            g.pc as i64,
            (g.mips * 100.0).round() as i64,
            (g.fps * 100.0).round() as i64,
            chip_id,
            g.key_code as i64,
            flags,
            g.auto_dpad.quarters() as i64,
        ]
    }
}

impl Drop for EmulatorSession {
    fn drop(&mut self) {
        let _ = self.tx.send(WorkerCommand::ReleaseAllKeys);
        let _ = self.tx.send(WorkerCommand::Shutdown);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Resolve a keymap from a built-in preset id (`sc6531e`, `ipro`, `mixx`), raw JSON/TOML
/// content string, or filesystem path.
pub fn resolve_keymap_input(spec_or_content: &str, chip: ChipVariant) -> Result<KeymapProfile, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    let trimmed = spec_or_content.trim();
    if trimmed.is_empty() {
        return Ok(KeymapProfile::default_for_chip(chip));
    }
    if let Some(preset) = KeymapProfile::by_preset_name(trimmed) {
        return Ok(preset);
    }
    // Support passing raw JSON/TOML content directly from Android SAF streams.
    if trimmed.starts_with('{') || trimmed.contains("[[keys]]") || trimmed.contains("name =") {
        let tmp_ext = if trimmed.starts_with('{') { "json" } else { "toml" };
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = std::env::temp_dir().join(format!(
            "sc6531_keymap_parse_{}_{seq}.{tmp_ext}",
            std::process::id(),
        ));
        std::fs::write(&tmp_path, trimmed)
            .map_err(|e| format!("cannot stage keymap text: {e}"))?;
        let res = KeymapProfile::load_from_file(&tmp_path);
        let _ = std::fs::remove_file(&tmp_path);
        return res;
    }
    KeymapProfile::resolve_spec(trimmed, chip)
}

#[derive(Serialize)]
struct PresetDto {
    id: &'static str,
    profile: KeymapProfile,
}

/// Export built-in keymap presets as JSON for Jetpack Compose.
pub fn built_in_presets_json() -> String {
    let list: Vec<PresetDto> = KeymapProfile::built_in_presets()
        .into_iter()
        .map(|(id, profile)| PresetDto { id, profile })
        .collect();
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
}

#[inline]
fn chip_from_int(v: JInt) -> ChipVariant {
    if v == 1 {
        ChipVariant::Sc6531ba
    } else {
        ChipVariant::Sc6531e
    }
}

#[inline]
unsafe fn session_mut<'a>(handle: JLong) -> Option<&'a mut EmulatorSession> {
    if handle == 0 {
        None
    } else {
        Some(unsafe { &mut *(handle as *mut EmulatorSession) })
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_sc6531emu_NativeCore_nativeCreate(
    _env: JniEnv,
    _cls: JClass,
) -> JLong {
    match EmulatorSession::start_idle() {
        Ok(session) => Box::into_raw(Box::new(session)) as JLong,
        Err(_) => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_com_sc6531emu_NativeCore_nativeDestroy(
    _env: JniEnv,
    _cls: JClass,
    handle: JLong,
) {
    if handle != 0 {
        unsafe {
            drop(Box::from_raw(handle as *mut EmulatorSession));
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_com_sc6531emu_NativeCore_nativeBoot(
    env: JniEnv,
    _cls: JClass,
    handle: JLong,
    name: JString,
    mode: JInt,
    chip: JInt,
    flash_bytes: JByteArray,
    sdboot1_bytes: JByteArray,
    fpmenu_bytes: JByteArray,
    sd_image_path: JString,
    load_addr: JLong,
    entry: JLong,
    keymap_spec: JString,
    realtime_syst: JBoolean,
) -> JBoolean {
    let Some(session) = (unsafe { session_mut(handle) }) else {
        return JNI_FALSE;
    };
    let chip_v = chip_from_int(chip);
    let mode_v = if mode == 0 {
        BootMode::Stage1BareMetal
    } else {
        BootMode::Stage2Mocor
    };
    let name_s = unsafe { get_string_opt(env, name) }.unwrap_or_else(|| "Android".to_string());
    let flash = unsafe { get_byte_array_opt(env, flash_bytes) }.filter(|v| !v.is_empty());
    let sdboot1 = unsafe { get_byte_array_opt(env, sdboot1_bytes) }.filter(|v| !v.is_empty());
    let fpmenu = unsafe { get_byte_array_opt(env, fpmenu_bytes) }.filter(|v| !v.is_empty());
    let sd_path = unsafe { get_string_opt(env, sd_image_path) }
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let km_spec = unsafe { get_string_opt(env, keymap_spec) }.filter(|s| !s.trim().is_empty());

    // Pre-validate boot payloads & keymap BEFORE touching the running VM or `last_boot`.
    match mode_v {
        BootMode::Stage1BareMetal if sdboot1.is_none() && fpmenu.is_none() => {
            session.last_error = Some("Stage 1: no boot payload provided".to_string());
            return JNI_FALSE;
        }
        BootMode::Stage2Mocor if flash.is_none() => {
            session.last_error = Some("Stage 2 (MOCOR): flash.bin bytes are not set".to_string());
            return JNI_FALSE;
        }
        _ => {}
    }
    if let Some(p) = &sd_path
        && !p.is_file()
    {
        session.last_error = Some(format!("SD image not found: {}", p.display()));
        return JNI_FALSE;
    }

    let resolved_spec = match km_spec.as_deref() {
        Some(raw) => match resolve_keymap_input(raw, chip_v) {
            Ok(_) => Some(raw.to_string()),
            Err(err) => {
                session.last_error = Some(err);
                return JNI_FALSE;
            }
        },
        None => None,
    };

    // If caller passed inline JSON/TOML keymap text, apply it right after reboot too.
    let inline_km = resolved_spec
        .as_deref()
        .filter(|s| s.trim().starts_with('{') || s.contains("[[keys]]") || s.contains("name ="))
        .and_then(|s| resolve_keymap_input(s, chip_v).ok());
    let boot_km_spec = if inline_km.is_some() {
        None
    } else {
        resolved_spec
    };

    session.boot(BootBytes {
        name: name_s,
        mode: mode_v,
        chip: chip_v,
        keymap_spec: boot_km_spec,
        flash_bytes: flash,
        sdboot1_bytes: sdboot1,
        fpmenu_bytes: fpmenu,
        sd_image_path: sd_path,
        load_addr: (load_addr >= 0).then_some(load_addr as u32),
        entry: (entry >= 0).then_some(entry as u32),
        realtime_syst: realtime_syst != 0,
    });
    if let Some(km) = inline_km {
        let _ = session.tx.send(WorkerCommand::SetKeymap(km));
    }
    JNI_TRUE
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_com_sc6531emu_NativeCore_nativeSetPaused(
    _env: JniEnv,
    _cls: JClass,
    handle: JLong,
    paused: JBoolean,
) {
    if let Some(session) = unsafe { session_mut(handle) } {
        session.set_paused(paused != 0);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_com_sc6531emu_NativeCore_nativeReset(
    _env: JniEnv,
    _cls: JClass,
    handle: JLong,
) -> JBoolean {
    let Some(session) = (unsafe { session_mut(handle) }) else {
        return JNI_FALSE;
    };
    match session.reset() {
        Ok(()) => JNI_TRUE,
        Err(err) => {
            session.last_error = Some(err);
            JNI_FALSE
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_com_sc6531emu_NativeCore_nativeSetPanelLayout(
    _env: JniEnv,
    _cls: JClass,
    handle: JLong,
    layout_mode: JInt,
) {
    if let Some(session) = unsafe { session_mut(handle) } {
        session.set_panel_layout(layout_mode);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_com_sc6531emu_NativeCore_nativeSetRawKey(
    _env: JniEnv,
    _cls: JClass,
    handle: JLong,
    hw_code: JInt,
    pressed: JBoolean,
) {
    if let Some(session) = unsafe { session_mut(handle) } {
        session.set_raw_key((hw_code & 0xFF) as u8, pressed != 0);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_com_sc6531emu_NativeCore_nativeReleaseAllKeys(
    _env: JniEnv,
    _cls: JClass,
    handle: JLong,
) {
    if let Some(session) = unsafe { session_mut(handle) } {
        session.release_all_keys();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_com_sc6531emu_NativeCore_nativeSetKeymap(
    env: JniEnv,
    _cls: JClass,
    handle: JLong,
    spec_or_content: JString,
    chip: JInt,
) -> JString {
    let Some(session) = (unsafe { session_mut(handle) }) else {
        return unsafe { new_string_utf(env, "{\"error\":\"invalid handle\"}") };
    };
    let text = unsafe { get_string_opt(env, spec_or_content) }.unwrap_or_default();
    match session.set_keymap(&text, chip_from_int(chip)) {
        Ok(km) => {
            let json = serde_json::to_string(&km).unwrap_or_else(|_| "{}".to_string());
            unsafe { new_string_utf(env, &json) }
        }
        Err(err) => {
            session.last_error = Some(err.clone());
            let payload = serde_json::json!({ "error": err }).to_string();
            unsafe { new_string_utf(env, &payload) }
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_com_sc6531emu_NativeCore_nativePullFrame(
    env: JniEnv,
    _cls: JClass,
    handle: JLong,
    pixel_buffer: JObject,
    last_pixel_seq: JLong,
    stats_out: JLongArray,
) -> JBoolean {
    let Some(session) = (unsafe { session_mut(handle) }) else {
        return JNI_FALSE;
    };
    let buf_slice = unsafe { direct_buffer_mut(env, pixel_buffer) };
    let stats = session.pull_frame(buf_slice, last_pixel_seq.max(0) as u64);
    unsafe { set_long_array(env, stats_out, &stats) };
    if (stats[STAT_FLAGS] & FLAG_PIXELS_UPDATED) != 0 {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_com_sc6531emu_NativeCore_nativeGetLastError(
    env: JniEnv,
    _cls: JClass,
    handle: JLong,
) -> JString {
    let Some(session) = (unsafe { session_mut(handle) }) else {
        return std::ptr::null_mut();
    };
    match &session.last_error {
        Some(err) => unsafe { new_string_utf(env, err) },
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_sc6531emu_NativeCore_nativeGetBuiltInPresetsJson(
    env: JniEnv,
    _cls: JClass,
) -> JString {
    let json = built_in_presets_json();
    unsafe { new_string_utf(env, &json) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_com_sc6531emu_NativeCore_nativeResolveKeymapJson(
    env: JniEnv,
    _cls: JClass,
    spec_or_content: JString,
    chip: JInt,
) -> JString {
    let text = unsafe { get_string_opt(env, spec_or_content) }.unwrap_or_default();
    match resolve_keymap_input(&text, chip_from_int(chip)) {
        Ok(km) => {
            let json = serde_json::to_string(&km).unwrap_or_else(|_| "{}".to_string());
            unsafe { new_string_utf(env, &json) }
        }
        Err(err) => {
            let payload = serde_json::json!({ "error": err }).to_string();
            unsafe { new_string_utf(env, &payload) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sc6531e_emu::periph::keypad::rc;
    use std::time::{Duration, Instant};

    #[test]
    fn resolves_presets_and_inline_json_toml_keymaps() {
        let mixx = resolve_keymap_input("mixx", ChipVariant::Sc6531ba).expect("mixx preset");
        assert_eq!(mixx.rows, 5);
        assert_eq!(mixx.cols, 8);
        assert_eq!(mixx.lookup_by_sc_code(0x0D), Some(rc(0, 0)));

        let json = serde_json::to_string(&mixx).unwrap();
        let from_json = resolve_keymap_input(&json, ChipVariant::Sc6531e).expect("inline json");
        assert_eq!(from_json.name, mixx.name);

        let toml_text = r#"
name = "Inline TOML"
rows = 2
cols = 2

[[keys]]
row = 0
col = 1
label = "OK"
sc_code = 13
"#;
        let from_toml = resolve_keymap_input(toml_text, ChipVariant::Sc6531e).expect("inline toml");
        assert_eq!(from_toml.name, "Inline TOML");
        assert_eq!(from_toml.lookup_by_sc_code(0x0D), Some(rc(0, 1)));
    }

    #[test]
    fn session_boots_from_bytes_pulls_frame_and_hot_swaps_keymap() {
        let mut session = EmulatorSession::start_idle().expect("start idle");
        let nops: Vec<u8> = std::iter::repeat_n(0xE1A0_0000u32.to_le_bytes(), 8)
            .flatten()
            .collect();
        session.boot(BootBytes {
            name: "AndroidTest".to_string(),
            mode: BootMode::Stage1BareMetal,
            chip: ChipVariant::Sc6531ba,
            keymap_spec: Some("ipro".to_string()),
            flash_bytes: None,
            sdboot1_bytes: Some(nops),
            fpmenu_bytes: None,
            sd_image_path: None,
            load_addr: None,
            entry: None,
            realtime_syst: false,
        });

        let mut buf = vec![0u8; 240 * 320 * 4];
        let start = Instant::now();
        let mut booted = false;
        while start.elapsed() < Duration::from_secs(2) {
            let stats = session.pull_frame(Some(&mut buf), u64::MAX);
            if (stats[STAT_FLAGS] & FLAG_BOOTED) != 0 {
                booted = true;
                assert_eq!(stats[STAT_CHIP], 1);
                assert_eq!(stats[STAT_WIDTH], 128);
                assert_eq!(stats[STAT_HEIGHT], 160);
                assert_ne!(stats[STAT_FLAGS] & FLAG_PIXELS_UPDATED, 0);
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(booted, "session must boot from in-memory bytes");

        let km = session.set_keymap("mixx", ChipVariant::Sc6531ba).expect("hot-swap mixx");
        assert_eq!(km.name, "MIXX (SC6531BA)");
        session.set_raw_key(rc(1, 1), true);
        session.release_all_keys();
    }

    #[test]
    fn rejects_keymap_json_missing_keys_and_cells_and_handles_failed_boot() {
        let err = resolve_keymap_input(r#"{"name":"Bad","rows":5,"cols":5}"#, ChipVariant::Sc6531e)
            .expect_err("must reject JSON missing both keys and cells");
        assert!(err.contains("keys") || err.contains("cells"), "{err}");

        let mut session = EmulatorSession::start_idle().expect("start idle");
        // Failed Stage 2 boot without flash bytes surfaces FLAG_ERROR cleanly without panic.
        session.boot(BootBytes {
            name: "BadStage2".to_string(),
            mode: BootMode::Stage2Mocor,
            chip: ChipVariant::Sc6531e,
            keymap_spec: None,
            flash_bytes: None,
            sdboot1_bytes: None,
            fpmenu_bytes: None,
            sd_image_path: None,
            load_addr: None,
            entry: None,
            realtime_syst: false,
        });
        let start = Instant::now();
        let mut saw_err = false;
        while start.elapsed() < Duration::from_secs(2) {
            let stats = session.pull_frame(None, 0);
            if (stats[STAT_FLAGS] & FLAG_ERROR) != 0 {
                saw_err = true;
                assert!(session.last_error.as_deref().is_some_and(|e| e.contains("flash")));
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(saw_err, "failed Stage 2 boot must surface FLAG_ERROR");

        // Verify bad hot-swap keymap leaves session alive and returns error.
        assert!(session.set_keymap(r#"{"name":"Nope"}"#, ChipVariant::Sc6531e).is_err());
        assert!(session.handle.is_some());
    }
}
