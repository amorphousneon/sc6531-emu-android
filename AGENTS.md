# AGENTS.md — Operational Playbook & Guardrails

Read this before modifying `sc6531e-emu`. These rules prevent regressions across Stage 1 (`fpdoom`/`fpj2me`) and Stage 2 (stock `flash.bin` MOCOR/ThreadX).

---

## Hard Rules

1. **100% Native Rust, Offline Builds, Zero Warnings:**
   - Never add Unicorn, QEMU, Python bindings, or online-only crates.
   - Always pass `--offline` to Cargo:
     - `cargo test --offline`
     - `cargo build --offline --release`
   - Every turn must end with **0 warnings** and **all tests passing** (currently `65/65`: 15 lib, 10 `armv5te`, 39 `sc6531e_bus`, 1 `single_step`).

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

Stage 2 has now **cleared BT/CP2 HCI init**, released **`Mutex_Stack`** (`0x0428_7E88`), unblocked **`T_P_APP`** (`0x0408_28A0`, `runs: 19 → 47`), and torn down the **itel boot logo** (`zip_decodes = 1,394`, +644 new pages):
- **Latest verified recon (`--steps 150000000 --stop-pc 0x00001cfc`):**
  - Stopped at `step = 63,419,460`, `PC = 0x0000_1CFC`, `LR = 0x0400_FBA7`, `SP = 0x0434_C6A0`, `r0 = 0x0002_C4C2`, `r1 = 0x0002_BF20`, `r2 = 0x8100_3000`, `CPSR = 0x2000_0033`
  - `cycles = 39,355,277,554` (`t = 189.21 s`), `zip_decodes = 1,394`, `unhandled_mmio = 80` (`0x8A00_2xxx`, `0x8900_00xx`), `1,154` unique exception vector hits, `WFI = 4,680`
  - `0x042C_6DC0[0..4] = [0, 1, 1, 0]`, `Mutex_Stack` `own_cnt = 0`, `T_P_APP` `runs = 47` (`state = 7` EVFLG), `0x0409_A7FC` `state = 5` QUEUE
  - Framebuffer: cleared (`0 / 20,480` non-black) after the itel boot logo
- **First action:** Disassemble `0x0400_FBA7` (the new `SCI_ASSERT` caller with `r2 = 0x8100_3000`) and identify/wire the `0x8A00_2xxx` and `0x8900_00xx` peripherals.
