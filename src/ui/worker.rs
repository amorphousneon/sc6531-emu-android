//! Desktop `egui` bridge around the headless emulation worker in [`crate::runtime`].

pub use crate::runtime::{
    BootBytes, BootRequest, FramePacket, Machine, Worker, WorkerCommand, WorkerStart, boot_bytes,
    boot_profile, boot_request, spawn_worker_with_wakeup,
};
use eframe::egui;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

/// Spawn the dedicated emulation worker thread, waking `ctx` on every publish.
pub fn spawn_worker(
    ctx: egui::Context,
    rx: Receiver<WorkerCommand>,
    shared: Arc<Mutex<FramePacket>>,
    start: WorkerStart,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    spawn_worker_with_wakeup(Arc::new(move || ctx.request_repaint()), rx, shared, start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::{Sc6531eBus, mem_map};
    use crate::config::{Profile, ProfileStore, expand_tilde_path};
    use crate::cpu::Cpu;
    use crate::periph::{FB_HEIGHT, FB_WIDTH, key_code};
    use crate::runtime::Orientation;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "sc6531e_worker_test_{}_{}_{}",
            std::process::id(),
            nanos,
            name
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn boot_profile_loads_readonly_and_sets_entries() {
        let dir = temp_dir("boot");
        let sdboot = dir.join("sdboot1.bin");
        let flash = dir.join("flash.bin");
        let nop = 0xE1A0_0000u32.to_le_bytes();
        std::fs::write(&sdboot, nop).unwrap();
        std::fs::write(&flash, [0xAAu8, 0x55, 0x12, 0x34]).unwrap();

        let mut p1 = Profile::default_stage1();
        p1.sdboot1 = Some(sdboot.clone());
        p1.flash_bin = Some(flash.clone());
        let m1 = boot_profile(&p1).expect("stage1 boot");
        assert_eq!(m1.cpu.pc(), mem_map::NOR_FDL1_BASE);
        let off = (mem_map::NOR_FDL1_BASE - mem_map::SRAM_BASE) as usize;
        assert_eq!(&m1.bus.sram[off..off + 4], &nop);
        assert_eq!(&m1.bus.nor[..4], &[0xAA, 0x55, 0x12, 0x34]);

        let mut direct = Profile::default_stage1();
        direct.fpmenu_or_fpdoom = Some(sdboot.clone());
        let md = boot_profile(&direct).expect("direct stage1 boot");
        assert_eq!(md.cpu.pc(), mem_map::PSRAM_ALIAS_BASE);
        assert_eq!(&md.bus.psram[..4], &nop);

        let mut p2 = Profile::default_stage2();
        p2.flash_bin = Some(flash.clone());
        let m2 = boot_profile(&p2).expect("stage2 boot");
        assert_eq!(m2.cpu.pc(), mem_map::NOR_BASE);
        assert_eq!(&m2.bus.nor[..4], &[0xAA, 0x55, 0x12, 0x34]);
        assert_eq!(m2.bus.chip, crate::config::ChipVariant::Sc6531e);
        assert_eq!(m2.bus.adi.chip, crate::config::ChipVariant::Sc6531e);
        p2.chip = crate::config::ChipVariant::Sc6531ba;
        let m2_ba = boot_profile(&p2).expect("stage2 ba boot");
        assert_eq!(m2_ba.bus.chip, crate::config::ChipVariant::Sc6531ba);
        assert_eq!(m2_ba.bus.adi.chip, crate::config::ChipVariant::Sc6531ba);
        assert_eq!(m1.bus.chip, crate::config::ChipVariant::Sc6531e);
        assert_eq!(m1.bus.adi.chip, crate::config::ChipVariant::Sc6531e);

        assert_eq!(std::fs::read(&sdboot).unwrap(), nop);
        assert_eq!(std::fs::read(&flash).unwrap(), [0xAAu8, 0x55, 0x12, 0x34]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn toml_string(path: &Path) -> String {
        toml::Value::String(path.to_string_lossy().into_owned()).to_string()
    }

    #[test]
    fn stage1_profile_toml_matches_cli_boot_config() {
        let real_sdboot = PathBuf::from("/home/amorphn/Downloads/prebuilt/sdboot1.bin");
        let real_fpmenu = PathBuf::from(
            "/home/amorphn/.gemini/antigravity/scratch/fpj2me-unified-fpdoomod/fpdoom/release/sdcard/fpbin/fpmain.bin",
        );
        let real_flash = PathBuf::from("/home/amorphn/original_firmware_backup/flash.bin");
        let real_sd = PathBuf::from("/home/amorphn/.local/share/sc6531e-emu/sd2.img");
        let mut cleanup_dir: Option<PathBuf> = None;
        let (sdboot1, fpmenu, flash, sd) = if [&real_sdboot, &real_fpmenu, &real_flash, &real_sd]
            .iter()
            .all(|p| p.is_file())
        {
            (real_sdboot, real_fpmenu, real_flash, real_sd)
        } else {
            let dir = temp_dir("stage1_equiv");
            let sdboot1 = dir.join("sdboot1.bin");
            let fpmenu = dir.join("fpmain.bin");
            let flash = dir.join("flash.bin");
            let sd = dir.join("sd2.img");
            std::fs::write(&sdboot1, [0x11u8, 0x22, 0x33, 0x44]).unwrap();
            std::fs::write(&fpmenu, [0x55u8, 0x66, 0x77, 0x88]).unwrap();
            std::fs::write(&flash, [0xAAu8, 0xBB, 0xCC, 0xDD]).unwrap();
            std::fs::write(&sd, [0x01u8, 0x02, 0x03, 0x04]).unwrap();
            cleanup_dir = Some(dir.clone());
            (sdboot1, fpmenu, flash, sd)
        };

        let toml_path = temp_dir("stage1_equiv_toml").join("profiles.toml");
        let toml_text = format!(
            "active = 0\n\n[[profiles]]\n\
             name = \"Stage 1: fpdoom\"\n\
             mode = \"Stage1BareMetal\"\n\
             sdboot1 = {}\n\
             fpmenu_or_fpdoom = {}\n\
             flash_bin = {}\n\
             extra_bins = [[\"sd\", {}]]\n\
             realtime_syst = true\n\
             show_body = true\n",
            toml_string(&sdboot1),
            toml_string(&fpmenu),
            toml_string(&flash),
            toml_string(&sd),
        );
        std::fs::write(&toml_path, toml_text).unwrap();
        let store = ProfileStore::load(&toml_path).expect("parse profiles.toml");
        let profile = store.profiles[0].clone();

        let mut cli_profile = Profile::default_stage1();
        cli_profile.name = "CLI: sdboot1.bin".to_string();
        cli_profile.fpmenu_or_fpdoom = Some(sdboot1.clone());
        cli_profile.flash_bin = Some(flash.clone());
        cli_profile.extra_bins.push(("sd".to_string(), sd.clone()));
        let cli_req = BootRequest {
            profile: cli_profile,
            load_addr: Some(0x4000_4000),
            entry: Some(0x4000_4000),
        };

        let m_profile = boot_request(&BootRequest::from_profile(profile)).expect("profile boot");
        let m_cli = boot_request(&cli_req).expect("cli boot");

        assert_eq!(m_profile.cpu.pc(), mem_map::NOR_FDL1_BASE);
        assert_eq!(m_profile.cpu.pc(), m_cli.cpu.pc());
        assert_eq!(m_profile.realtime_syst, m_cli.realtime_syst);
        let sram_off = (mem_map::NOR_FDL1_BASE - mem_map::SRAM_BASE) as usize;
        let payload = std::fs::read(&sdboot1).unwrap();
        let end = sram_off + payload.len();
        assert_eq!(&m_profile.bus.sram[sram_off..end], payload.as_slice());
        assert_eq!(&m_cli.bus.sram[sram_off..end], payload.as_slice());
        assert_eq!(m_profile.bus.sram, m_cli.bus.sram);

        let flash_bytes = std::fs::read(&flash).unwrap();
        let n = flash_bytes.len().min(mem_map::NOR_SIZE);
        assert_eq!(&m_profile.bus.nor[..n], &flash_bytes[..n]);
        assert_eq!(m_profile.bus.nor, m_cli.bus.nor);

        let expected_sd = expand_tilde_path(&sd);
        assert!(m_profile.bus.sdio.has_card());
        assert_eq!(
            m_profile.bus.sdio.backing_path.as_deref(),
            Some(expected_sd.as_path())
        );
        assert_eq!(m_profile.bus.sdio.backing_path, m_cli.bus.sdio.backing_path);
        assert_eq!(m_profile.bus.sdio.image_len(), m_cli.bus.sdio.image_len());

        if let Some(dir) = cleanup_dir {
            let _ = std::fs::remove_dir_all(dir);
        }
        let _ = std::fs::remove_dir_all(toml_path.parent().unwrap());
    }

    #[test]
    fn stage1_sdboot1_boots_with_or_without_fpmenu_reference() {
        let dir = temp_dir("stage1_fpmenu");
        let sdboot = dir.join("sdboot1.bin");
        let fpmenu = dir.join("fpmain.bin");
        let sd = dir.join("sd.img");
        let payload = [0xDEu8, 0xAD, 0xBE, 0xEF];
        std::fs::write(&sdboot, payload).unwrap();
        std::fs::write(&fpmenu, [1u8, 2, 3, 4]).unwrap();
        std::fs::write(&sd, [5u8, 6, 7, 8]).unwrap();

        for second in [None, Some(fpmenu.clone())] {
            let mut profile = Profile::default_stage1();
            profile.sdboot1 = Some(sdboot.clone());
            profile.fpmenu_or_fpdoom = second;
            profile
                .extra_bins
                .push(("sd".to_string(), sd.clone()));
            let machine = boot_profile(&profile).expect("stage1 boot");
            assert_eq!(machine.cpu.pc(), mem_map::NOR_FDL1_BASE);
            let off = (mem_map::NOR_FDL1_BASE - mem_map::SRAM_BASE) as usize;
            assert_eq!(&machine.bus.sram[off..off + payload.len()], &payload);
            assert!(machine.bus.sdio.has_card());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn worker_publishes_stage1_boot_failure() {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Mutex::new(FramePacket::default()));
        let mut profile = Profile::default_stage1();
        profile.sdboot1 = Some(PathBuf::from("/definitely/missing/sdboot1.bin"));
        let handle = spawn_worker(
            egui::Context::default(),
            rx,
            shared.clone(),
            WorkerStart::Request(BootRequest::from_profile(profile)),
        )
        .expect("spawn");
        let start = Instant::now();
        let mut seen_error = None;
        while start.elapsed() < Duration::from_secs(2) {
            let g = shared.lock().unwrap();
            if let Some(err) = &g.error {
                seen_error = Some(err.clone());
                break;
            }
            drop(g);
            std::thread::sleep(Duration::from_millis(5));
        }
        tx.send(WorkerCommand::Shutdown).unwrap();
        handle.join().expect("join");
        let err = seen_error.expect("Stage 1 boot failure must reach FramePacket.error");
        assert!(err.contains("sdboot1") || err.contains("read-only"), "{err}");
        {
            let g = shared.lock().unwrap();
            assert!(!g.booted);
        }
    }

    fn boot_err(profile: &Profile) -> String {
        match boot_profile(profile) {
            Ok(_) => panic!("expected boot error"),
            Err(err) => err,
        }
    }

    #[test]
    fn missing_boot_paths_return_errors() {
        let mut p1 = Profile::default_stage1();
        assert!(boot_err(&p1).contains("no boot payload"));
        p1.sdboot1 = Some(PathBuf::from("/definitely/missing/sdboot1.bin"));
        assert!(boot_err(&p1).contains("read-only"));

        let p2 = Profile::default_stage2();
        assert!(boot_err(&p2).contains("not set"));
    }

    #[test]
    fn worker_reboots_and_handles_key_events() {
        let dir = temp_dir("worker");
        let sdboot = dir.join("sdboot1.bin");
        let flash = dir.join("flash.bin");
        let nops: Vec<u8> = std::iter::repeat_n(0xE1A0_0000u32.to_le_bytes(), 8)
            .flatten()
            .collect();
        std::fs::write(&sdboot, &nops).unwrap();
        std::fs::write(&flash, vec![0u8; 64]).unwrap();

        let mut p1 = Profile::default_stage1();
        p1.name = "T1".into();
        p1.sdboot1 = Some(sdboot.clone());
        let mut p2 = Profile::default_stage2();
        p2.name = "T2".into();
        p2.flash_bin = Some(flash.clone());

        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Mutex::new(FramePacket::default()));
        let handle = spawn_worker(
            egui::Context::default(),
            rx,
            shared.clone(),
            WorkerStart::Request(BootRequest::from_profile(p1)),
        )
        .expect("spawn");

        let wait_for = |pred: &dyn Fn(&FramePacket) -> bool| {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(2) {
                {
                    let g = shared.lock().unwrap();
                    if pred(&g) {
                        return true;
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        };

        assert!(wait_for(&|p| p.booted && p.profile_name == "T1"));
        tx.send(WorkerCommand::KeyEvent {
            code: key_code::CENTER,
            pressed: true,
        })
        .unwrap();
        assert!(wait_for(&|p| p.key_code == key_code::CENTER));
        tx.send(WorkerCommand::SetPaused(true)).unwrap();
        assert!(wait_for(&|p| p.paused));
        tx.send(WorkerCommand::Reboot(p2)).unwrap();
        assert!(wait_for(&|p| p.booted && p.profile_name == "T2" && !p.paused));
        tx.send(WorkerCommand::Shutdown).unwrap();
        handle.join().expect("worker join");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn metadata_publish_keeps_latest_pixels_and_auto_rotation() {
        let (_tx, rx) = mpsc::channel();
        let shared = Arc::new(Mutex::new(FramePacket::default()));
        let mut worker = Worker::new(Arc::new(|| {}), rx, shared.clone());
        let mut machine = Machine::new(Cpu::new(), Sc6531eBus::new(), false, "meta");
        machine.bus.display.gc9106.fb_width = FB_HEIGHT;
        machine.bus.display.gc9106.fb_height = FB_WIDTH;
        machine.bus.display.gc9106.madctl = 0x60;
        machine.bus.display.gc9106.framebuffer[0] = 0xF800;
        worker.profile_name = "meta".to_string();
        worker.machine = Some(machine);

        worker.publish(true);
        let (pixels0, dims0, pixel_seq0, frame_seq0, auto0) = {
            let g = shared.lock().unwrap();
            (
                g.pixels.clone(),
                (g.fb_w, g.fb_h),
                g.pixel_seq,
                g.frame_seq,
                g.auto_dpad,
            )
        };
        assert_eq!(dims0, (FB_HEIGHT, FB_WIDTH));
        assert_eq!(&pixels0[..4], &[0xFF, 0, 0, 0xFF]);
        assert_eq!(pixel_seq0, 1);
        assert_eq!(auto0, Orientation::Deg270Cw);

        worker.publish(false);
        worker.publish(false);
        {
            let g = shared.lock().unwrap();
            assert_eq!(g.pixels, pixels0);
            assert_eq!((g.fb_w, g.fb_h), dims0);
            assert_eq!(g.pixel_seq, pixel_seq0);
            assert_eq!(g.frame_seq, frame_seq0 + 2);
            assert_eq!(g.madctl, 0x60);
            assert_eq!(g.auto_dpad, Orientation::Deg270Cw);
            assert_eq!(g.profile_name, "meta");
        }

        worker
            .machine
            .as_mut()
            .unwrap()
            .bus
            .display
            .gc9106
            .framebuffer[0] = 0x07E0;
        worker.publish(true);
        {
            let g = shared.lock().unwrap();
            assert_eq!(&g.pixels[..4], &[0, 0xFF, 0, 0xFF]);
            assert_eq!(g.pixel_seq, pixel_seq0 + 1);
            assert_eq!(g.frame_seq, frame_seq0 + 3);
            assert_eq!((g.fb_w, g.fb_h), dims0);
        }
    }
}
