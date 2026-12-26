# AGENTS.md — Operational Playbook & Guardrails

Read this before modifying `sc6531e-emu`. These rules prevent regressions across Stage 1 (`fpdoom`/`fpj2me`) and Stage 2 (stock `flash.bin` MOCOR/ThreadX).

---

## Hard Rules

1. **100% Native Rust, Offline Builds, Zero Warnings:**
   - Never add Unicorn, QEMU, Python bindings, or online-only crates.
   - Always pass `--offline` to Cargo:
     - `cargo test --offline`
     - `cargo build --offline --release`
   - Every turn must end with **0 warnings** and **all tests passing** (currently `71/71`: 15 lib, 10 `armv5te`, 45 `sc6531e_bus`, 1 `single_step`).

2. **Protect External Files & Read-Only References:**
   - `/mnt/hdd/nokia105-emu` is a **strictly read-only** hardware reference. Never modify it and never copy proprietary assets from it.
   - Never modify `/home/amorphn/original_firmware_backup/flash.bin` on disk. SFC page program / sector erase **must remain in-memory only** (`Sfc::write32_with_nor` operating on `self.nor: Vec<u8>`).
   - Never use `/home/amorphn/Documents/fpdoom` (reference `/tmp/fpdoom-upstream` if present).

3. **Zero Stage 1 Regressions:**
   - Keep `MMU=0` (`Cp15::mmu_enabled() == false`) zero-overhead — do **not** allocate the TLB unless the MMU is actually enabled.
   - Preserve `0x8100_0024` 23-bit free-running counter behavior, `SYST_VALUE` (`0x8100_300C`) double-read equality debounce (never increment on read), and live GUI realtime `SYST` mode.
   - Preserve `sdboot1 → fpmenu → fpdoom / fpj2me` compatibility and write-through SDIO0 persistence.

4. **Repository Hygiene:**
   - Delete any temporary diagnostic tests (`tests/diag_*.rs`) and `/tmp/*.ppm` / `*.png` dumps before finishing a turn.
   - Do not commit `/target`, firmware dumps, WADs, JARs, SD images, or temporary screenshots.

---

## Debugging Methodology

### What TO Do
- **Zero guessing:** Always disassemble `flash.bin` (`arm-none-eabi-objdump -D -b binary -m arm [-M force-thumb]`) and inspect live `PC`, `LR`, `SP`, and registers before modeling or stubbing a peripheral.
- **Cross-reference hardware docs:** Check `/mnt/hdd/nokia105-emu/` (`docs/BOOT.md`, `adi.py`, `battery.py`, `dsp.py`, `efuse.py`, `eic.py`, `gpio.py`, `lzma_engine.py`, `pmic.py`, `sfc.py`).
- **Trap `SCI_ASSERT` at entry (`0x0000_1CFC`):** `LR=0x0000_78B3`, `0x0000_1C2C`, and `0x0000_1A86` are post-assert shutdown/halt tails. Always use `--stop-pc 0x00001cfc` (or a temporary entry trace) to catch the *real* caller and arguments.
- **Verify IRQ mappings from RAM:** ThreadX's live 58-entry IRQ table at `0x042C_1A8C` is the ground truth for `INTC0`/`INTC1`/`INTC2` bit assignments.
- **Add focused regression tests:** Every new CPU invariant or peripheral handshake gets a unit test in `tests/armv5te.rs` or `tests/sc6531e_bus.rs`.
- **Keep Stage 2 loops fast:** Use `./target/release/sc6531e-emu --flash <path> --recon --steps <N>` for multi-million-step traces.

### What NOT to Do
- Do **not** blindly stub MMIO addresses with magic ready values without disassembling the caller first.
- Do **not** break **ARM926EJ-S Base Restored Abort semantics** in `src/cpu/mod.rs` (restoring `cpsr` and `regs` on `MmuBus` Data Abort is required for demand-paged `LDMIA r1!` instructions).
- Do **not** assume Nokia 105 calibration constants (e.g., VBAT ADC raw values) match the itel it2163 without checking the firmware's own NV calibration table.
- Do **not** mutate `SYST_VALUE` inside `read32()`.
- Do **not** gate ARM926EJ-S `WFI` fast-forward on `CPSR.I == 0` — real ARM926EJ-S wakes from `WFI` (`MCR p15, 0, rX, c7, c0, 4`) on any unmasked `INTC` IRQ/FIQ regardless of `CPSR.I/F`, and ThreadX enters `WFI` at `0x4000_014C` with `I = 1`.
- Do **not** break `unhandled_mmio_is_deduplicated` (it uses unmapped `0x8E00_0010`).

---

## Immediate Next Mission

Stage 2 is now a **fully live, interactive MOCOR phone**: home screen (`mocor_home_complete.png`: **`00:00`**, **`01/01/2021 FRI`**, **`1/2 Insert SIM`**, **`Menu / Contacts`**, Dual **SIM1/SIM2**, blue **`BT`**, green **battery**) **plus working keypad-driven apps** — `LSOFT` opens the 3×3 icon Menu (blue theme, `528` colors), `RSOFT` opens Contacts, `DIAL`/digits open and drive the dialer ("Enter number"), all via real `INTC0` bit 12 keypad IRQs into MOCOR's own ISR (`0x0002_7926`), with **zero red-logo reverts**:
- **Root cause of the red `itel` logo revert (now fixed):** the SC6531E LCDC never paints the panel directly — every `CTRL` bit-3 refresh composes bg_color → IMG0 → OSD1 and routes the picture through the **CAP block** (`+0xE0..+0xF0`): `CAP_CTRL` bit 0 = 1 → **capture to memory** at `CAP_BASE<<2` (MOCOR composes its UI into `0x040d3300`; panel untouched); bit 0 = 0 with `CAP_BASE<<2` = SPI1 TXD (`0x6900_0000`) → **stream to panel** (fpdoom's `lcdc_init` path); else discard. Verified against `/mnt/hdd/nokia105-emu/lcd.py` and `/tmp/fpdoom-upstream/ums9117/syscode.c`. Modeled as `CaptureMode` in `src/periph/display.rs` + `copy_lcdc_framebuffer` (`src/bus/sc6531e.rs`); all `self_flip`/`partial-preserve`/`has_composited_frame` hacks removed.
- **Keypad contract (fixed):** `KPD_INT_CLR` (`+0x10`) write-1-clears `INT_RAW` latches only; `KPD_KEY_STATUS` (`+0x2C`) latches the last per-slot byte across release and `INT_CLR` (MOCOR's deferred handler decodes releases from it); slots start at `0x08` (`KEY_STATUS_EMPTY`); IRQ line = `INTC0` bit **12**. A per-slot overflow queue preserves fast repeated taps while a slot's raw bit is still latched (Stage 1 `fpmenu` polls `sys_event` at frame granularity; without it, `DOWN DOWN` coalesced into one event) — edges re-latch from the queue on each `INT_CLR` acknowledgement.
- **Verified state (`zip_decodes = 2,174`, `unhandled_mmio = 0`, `72/72` tests green, `0` warnings, Stage 1 retris smoke byte-identical to HEAD):** home renders in `50` refreshes; `LSOFT DOWN CENTER` (the old FM-app hang on `0x042c2e44`) now ends cleanly in WFI.
- **Next frontier:** drain `Q_P_LAYER1` (`T_P_LAYER1` blocks on the unemulated GSM DSP/TDMA baseband, `INTC0` bit 21 / `0x3000_xxxx`; queue hits `40/40` at `t ≈ 140 s`) by modeling minimal TDMA frame-ack IRQs; audio codec/speaker output.
