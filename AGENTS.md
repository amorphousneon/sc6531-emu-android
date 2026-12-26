# AGENTS.md — Operational Playbook & Guardrails

Read this before modifying `sc6531e-emu`. These rules prevent regressions across Stage 1 (`fpdoom`/`fpj2me`) and Stage 2 (stock `flash.bin` MOCOR/ThreadX).

---

## Hard Rules

1. **100% Native Rust, Offline Builds, Zero Warnings:**
   - Never add Unicorn, QEMU, Python bindings, or online-only crates.
   - Always pass `--offline` to Cargo:
     - `cargo test --offline`
     - `cargo build --offline --release`
   - Every turn must end with **0 warnings** and **all tests passing** (currently `70/70`: 15 lib, 10 `armv5te`, 44 `sc6531e_bus`, 1 `single_step`).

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

Stage 2 now renders the **live composited MOCOR UI** (`comp_r104.png`: Dual **SIM1/SIM2**, blue **`BT`**, green **battery** icon alpha-blended over the red/white **itel** screen!) with `LCDC` `OSD1` RGB565/ARGB8888 compositing, `unhandled_mmio = 0`, and **`69/69` tests green**:
- **Latest verified state (`zip_decodes = 2,174`, `unhandled_mmio = 0`, `735` IRQs):**
  - Refresh `#97` (`t = 13.67 s`, `comp_r97.png`): `20,480 / 20,480` non-black, `77` colors (**itel** logo).
  - Refresh `#104` (`t = 13.68 s`, `comp_r104.png`): `20,344 / 20,480` non-black, `84` colors (Dual SIM `!`, blue `BT`, green battery over **itel** screen).
  - UI threads are **healthy & idle**: `T_P_APP` (`0x0408_28A0`, `runs = 167`) on `"Q_P_APP"` (`0x0408_295C`) and `T_LCD` (`0x0428_6800`, `runs = 149`) on `"LCD TASK SEMAPHORE"`. Injecting a test keypress + `INTC0` bit 9 woke `T_P_APP` (`runs: 167 → 217`).
  - The `t = 140.04 s` assert (`threadx_os.c:682`, `TX_QUEUE_FULL`) is **`Q_P_LAYER1` (`0x0409_9EE4`, `40 / 40`)**, because GSM baseband task **`T_P_LAYER1` (`0x0409_9E28`, `runs = 1`)** waits on `EVFLG "T_P_LAYER1"` (`0x0409_9F1C`) for unemulated DSP/TDMA interrupts (`INTC0` bit 21).
- **First action:** Disassemble `0x0000_BB99` (`INTC0` bit 9 keypad ISR) — live keypresses raise `INTC0` bit 9 (`0x0000_0200`) and wake `T_P_APP` (`runs: 167 → 217`), but `KPD_INT_RAW` stays `0x1` and no refresh past `#104` fires yet. Also decide whether to reverse-engineer the minimal GSM DSP/TDMA wake handshake to keep `T_P_LAYER1` draining `Q_P_LAYER1`.
