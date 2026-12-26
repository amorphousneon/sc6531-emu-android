# Engineering Devlog — `sc6531e-emu`

A chronological technical log of bring-up milestones, root-cause investigations, and hard-won bugs solved across **Stage 1** (`fpdoom` / `fpj2me`) and **Stage 2** (stock MOCOR / ThreadX RTOS cold-boot on the itel it2163).

---

## Stage 1 — Bare-Metal ARM926EJ-S & `fpdoom` Ecosystem (`v0.1-stage1`)

### M0 & M1 — Pure-Rust ARM926EJ-S Core
- Built the ARMv5TE + Thumb-1 interpreter from scratch (`src/cpu/`): full mode banking (`USR/SYS/SVC/IRQ/FIQ/ABT/UND`), `SPSR` save/restore, barrel shifter edge cases (`LSR #0 → 32`, `ASR #0 → 32`, `ROR #0 → RRX`, inverted borrow on `SUB`/`SBC`), `CLZ`, `BLX` imm/reg, `LDRD`/`STRD`, DSP multiplies (`SMULxy`/`SMLAxy`/`SMLAWy`/`SMULWy`/`SMLALxy`), saturating `Q*` ops, unaligned `LDR` rotation, and `LDM`/`STM` writeback rules.
- Added an optional `SingleStepTests/ARM7TDMI` harness in `tests/single_step.rs` alongside targeted ARMv5TE tests in `tests/armv5te.rs`.

### M2 & M3 — `retris.bin` Bring-Up
- **CP15 D-cache clean loop stall (`0x1400_5224`):** `retris.bin` spun on `MRC p15, 0, APSR_nzcv, c7, c14, 3; BNE 0x14005224`. Returning `0x4000_0000` (`Z = 1`) for `(op1=0, crn=7, crm=10|14, op2=3)` broke the loop without overwriting `r15`.
- **SDIO0 (`0x2070_0000`):** Disassembled `0x1400_8A30..0x1400_8A60` and implemented clock-stable/auto-reset semantics on `+0x2C`, then full SDMA block transfers (`CMD17`/`CMD18`/`CMD24`/`CMD25`) backed by a FAT32 `.img` file.
- **NOR Alias (`0x1000_0000`) & Hardware LZMA (`0x20E0_0000`):** Mapping `0x1000_0000` unblocked the firmware pinmap scan, leading directly to the SC6531E `ZIPDEC` decompressor (`0x5A`-prefixed Spreadtrum LZMA). Wrote a zero-dependency native Rust LZMA decoder (`sprd_lzma_decompress`) verified byte-for-byte.
- **`SYST_VALUE` Debounce (`0x8100_300C`):** `fpdoom`'s `sys_timer_ms()` double-reads `SYST_VALUE` until two consecutive reads match, so it must *never* increment on read. Advanced it via CPU cycles in headless mode and wall-clock `Instant` in live GUI mode.
- **SPI1 Status & Keypad Matrix:** Exposed `TX_FIFO_REALLY_EMPTY` (`+0x28` bit 8) and `TX_FIFO_EMPTY` (`+0x34` bit 7, busy bit 8 = 0) to get first pixels in `retris.bin`. Live play caught swapped directions: `KPD_KEY_STATUS` (`+0x2C`) packs **`(col << 4) | row`**, not `(row << 4) | col`.

### Chain-Boot (`sdboot1` → `fpmenu` → `fpdoom` & `fpj2me`)
- **Full chain-boot:** Built `sdboot1.bin`, `fpmenu.bin`, `fpdoom.bin`, and a partitioned FAT32 SD image with `doom1.wad`, achieving live playable Doom 1 through the bootloader menu.
- **UI geometry & orientation:** Implemented dynamic `128×160` ↔ `160×128` framebuffer sizing backed by a `160×128` pixel array, `LCDC` out-of-rect `bg_color` clearing (removing the bottom static strip in Doom), and composed `Rotate` (`F2`) + `Layout` (`F3`) + `KeyRot` (`F4`) auto-rotation (`MADCTL` `0x60` → `90° CCW`, `0xA0` → `90° CW`).
- **SDIO0 write-through persistence:** Added backing-file writeback for `CMD24`/`CMD25` so `fpjvm_err.txt`, RMS saves, and screenshots persist to disk on `--sd`.
- **`fpj2me` `ClassNotFoundException` root cause:** While `blurracing.jar` booted at 30 FPS, `ac1.jar` and `gowb.jar` failed with `ClassNotFoundException: GLoftASCR` even though the class was present inside the JAR. An SDIO read integrity trace proved every sector from `--sd` matched PSRAM byte-for-byte — the bug was inside `fpj2me.bin`'s **8.3 uppercase `.JAR` classpath parser (`0x1401_E70E..0x1401_E74E`)**, not in the emulator's SDIO0 or ARMv5TE core.

---

## Stage 2 — Stock MOCOR / ThreadX Cold-Boot (`flash.bin`)

Goal: cold-boot an unmodified 4 MiB **itel it2163** `flash.bin` from `0x0000_0000` (`CPSR = 0x0000_00D3`).

### 1. CP15 MMU & Dual INTC Dispatch
- Added ARMv5TE MMU translation in `src/cpu/cp15.rs`: 1 MiB sections, 2-level coarse/fine page tables (64 KiB large, 4 KiB small, 1 KiB tiny pages), domain checks, `S`/`R`/`AP` permissions, `DFSR`/`IFSR`/`FAR`, high vectors (`c1.V`), and a lazily allocated 256-entry direct-mapped TLB flushed on `c2`/`c8` and `c1.{M,S,R}` changes (keeping Stage 1 `MMU=0` at zero overhead).
- Replaced the dummy interrupt stubs with `Intc` (`INTC0` `0x8000_0000`, `INTC1` `0x8000_1000`) and wired unmasked IRQ/FIQ entry directly into `Cpu::step`.

### 2. `ADI_RD_DATA` Echoed Offset Bits (`0x8200_000C`)
- **Symptom:** Right after enabling the MMU (`TTBR = 0x043C_0000`), `flash.bin` wrote `0x20A0_0200 = 0x0000_0004` at `pc=0x0000_052C` and branched via `LR=0x0000_6403` into zero-filled PSRAM.
- **Root cause:** `ADI_RD_DATA` (`0x8200_000C`) returned only the 16-bit data without echoing the requested analog offset in **bits `[27:16]`**. The firmware's ADI read wrapper detected the mismatch and jumped into its abort/assert path before unpacking PSRAM.
- **Fix:** Echo `(offset & 0x0FFF) << 16` into `RD_DATA` bits `[27:16]` alongside bit 31 = `0` (ready).

### 3. PMIC Analog Handshake (`0x8200_1000..=0x8200_1FFF`)
- **Symptom:** Boot stalled in the PMIC/LDO polling loop at `0x0000_6ECC` / `0x0000_BDCA`.
- **Fix:** Implemented the SC6531E PMIC analog register bank in `src/periph/adi.rs`:
  - `PWR_PROTECT` (`0x8200_1588`): locked reads `0`, writing key `0x6E7F` unlocks to `0x8000`.
  - Slow-clock calibration (`0x8200_1080..=0x10A8`): `CAL_START → CAL_DONE`, cleared via `CAL_CLR`.
  - ADC (`0x8200_1300..=0x135C`): `ADC_DONE` handshake and valid channel/temp readings (`DEFAULT_TEMP_RAW = 0x0400`).
  - `RTC_SPARE` (`0x8200_11D0 = 0xBB00`), `CODEC` (`0x8200_13D4`), and default LDO supply registers.

### 4. GPIO (`0x8A00_0000`) & Bus Monitor (`0x2040_0000`) → First `ZIPDEC` & UART0
- **Symptom:** After 1.51M real init instructions, `flash.bin` parked at `0x0000_1C2C` (`LR=0x0000_640B`, `r0=2`).
- **Fix:** Added multi-bank `GPIO` (`DATA` masked by `DMSK`, `DIR`, `IEV`, `IE`, `RIS`, `MIS`, `IC`) and `Bus Monitor` R/W storage (`0x2040_0000..=0x2040_0FFF`).
- **Milestone:** Immediately hit **`zip_decodes = 1`**, `unhandled_mmio = 0`, 0 exceptions, and printed the first **UART0 HDLC diag frame** (`~      þ ~`).

### 5. DSP Boot-Ack (`0x3000_0000`) & PMIC EIC (`0x8200_1200`)
- **Symptom:** Stalled inside `dsp_boot_ack` (`0x0000_0C20..0x0000_0C54`) waiting for `[r0, #4] == 1`.
- **Fix:** Implemented `src/periph/dsp.rs` (`0x3000_0FE0 = 3 → 0x3000_0FE4 = 1`, `0x3000_0002` returns `ACK_ALL = 0x0007`, `CMD_START` asserts `INTC0` bit 21, cleared via `0x8B00_0160`).
- Also wired **PMIC EIC** (`0x8200_1200..=0x127C`, `ANA_INT_STS`/`EN` bit 5 → `INTC1` bit 4 / IRQ 36, `BLOCK_RESET` `0x8200_1414` bit 3) with `PBINT` (`1 << 1`) asserted active-high on cold boot (empirically confirmed: `eic_in=0x0002` makes `0x0400_0A28` return `1`, while `0x0000` immediately powers off).

### 6. SFC SPI NOR Command Engine (`0x20A0_0000`) → Demand Paging Live
- **Symptom:** `flash.bin` looped into `SCI_ASSERT` (`0x0000_1CFC → 0x0000_1A86`) because `bl 0x55D08` returned `0x0000_0000` instead of `0x0008_2620`, failing the `"SPRD"`/`"NPAC"` container header check at `0x0000_E534..0xE540`.
- **Fix:** Implemented `Sfc::write32_with_nor` in `src/periph/sfc.rs`:
  - `0x9F` JEDEC ID (`0xEF4016` on chip 0, `0` on unpopulated chip 1)
  - `0x05/0x35/0x15` status regs, `0x06/0x04` WREN/WRDI, `0x01/0x31/0x11` WRSR, `0x4B` unique ID
  - `0x03/0x0B/0x3B/0x6B/0xBB/0xEB` NOR reads
  - `0x02/0x32` page program (1→0 AND semantics + 256-byte wrap) and `0x20/0x52/0xD8` / `0xC7/0x60` erases **strictly in memory** (CPU XIP remains read-only; `flash.bin` on disk is never modified)
- **Milestone:** Cleared `"SPRD"` check and `0x0002_CCF4` NOR NV write (`0x003D_7FE4`); MOCOR enabled demand paging (**`zip_decodes = 5`**, 4 page-fault aborts handled cleanly).

### 7. Digital EIC (`0x8A00_1000`)
- Implemented `src/periph/eic.rs` (`DATA`, `DMSK`, `IEV`, `IE`, `RIS`, `MIS`, `IC`, `TRIG`, `TIME[0..16]`) with active-low `LINE_HEADSET = 1 << 1` default high (unplugged), wired to `INTC0` bit 11.

### 8. itel it2163 VBAT ADC Calibration Curve (`DEFAULT_VBAT_RAW = 3338`)
- **Symptom:** Right after arming `INTC0` and `INTC1`, `flash.bin` entered clean shutdown (`0x0400_2ED0 → 0x0400_19AC → 0x0000_0A1C`).
- **Root cause:** Our initial VBAT raw ADC value (`2568`, borrowed from Nokia 105) decoded under the **itel it2163 NV calibration table** (`[3504, 4200, 1209, 1000]`) to **`3069 mV`** — critical low battery! MOCOR was gracefully shutting down to protect an "empty" battery.
- **Fix:** Set `DEFAULT_VBAT_RAW = 3338` (`~4000 mV` under the it2163 curve).
- **Milestone:** Jumped straight from `zip_decodes = 5` to **`zip_decodes = 27`** (25 demand-paging aborts, including `0x0850_0000` UI resources).

### 9. ARM926EJ-S Base Restored Abort Model → **Official itel Boot Logo** (`v0.2-itel-logo`)
- **Symptom:** Demand-paged load of `sres0001` (`0x0850_0000`) failed its header check after a Data Abort.
- **Root cause:** `LDMIA r1!, {r3-r6}` at `0x0005_33A4` incremented `r1` from `0x0850_0000` to `0x0850_0010` *before* raising the translation abort. After the OS paged in `0x0850_0000` and retried the instruction, it read from `0x0850_0010` instead of `0x0850_0000`.
- **Fix:** Snapshot `cpsr` and `regs` before executing an instruction with `mmu_on`, and restore them before calling `raise_exception(Exception::DataAbort, pc)` when `MmuBus` records a fault (matching ARM926EJ-S Base Restored Abort behavior).
- **Milestone:** Added AHB DMA backing (`0x2010_0000`), and stock `flash.bin` rendered the official red-and-white **itel boot logo** (**`20,480 / 20,480`** non-black pixels, 77 unique colors)!

### 10. AON APB Power Domain, RF Cal, Real Timers/`SYST` & `WFI` → **Live ThreadX RTOS**
- **AON APB power-domain handshake (`0x8B00_0274 → 0x8B00_0278`):** Cleared `SCI_ASSERT` at `0x0002_833B` (`r0=0xEAEA0002`, `r1=5`) by reporting bits `[14:10] = 7` when `0x8B00_0274` bit 25 (`0x0200_0000`) is set (supporting SET/CLR aliases).
- **RF / AFE polls (`0x8800_xxxx`, `0x8D00_xxxx`):** Exposed ready bits on `0x8800_20E0` (bits 28 & 24), `0x8800_2038` (bit 0), and `0x8800_20CC` (bit 16).
- **Real SC6531E timer/`SYST` layout & IRQ table:** Dumped ThreadX's own initialized IRQ table at `0x042C_1A8C` and disassembled `0x0007_D8A0..0x0007_D956` / `0x0003_6CE0..0x0003_6D9C`:
  - Fixed swapped offsets: per-timer **`+0x00 LOAD`, `+0x04 VALUE`, `+0x08 CTRL` (bit 7 = enable, bit 6 = periodic), `+0x0C INT` (bit 0 = `INT_EN`, bit 1 = `INT_RAW`, bit 2 = `INT_MASK`, bit 3 = `INT_CLR`)**.
  - Wired exact `INTC0` bits: `TIM0`/`TIM3` = 4, `TIM1`/`TIM4` = 5, `TIM2` = 6 (26 MHz = 8 CPU cycles/tick), `TIM5` = 9, `SYST` = 24.
- **`WFI` fast-forward & final MMIO stubs:** Handled `MCR p15, 0, rX, c7, c0, 4` (`idle_skip_cycles()`) in headless mode and added R/W backing for `0x8200_3000..=0x3FFF` and `0x8F00_0000..=0x0FFF`.
- **Milestone:** **Live ThreadX RTOS** — **`zip_decodes = 735`**, **`unhandled_mmio = 0`**, **`128` real IRQs** (`INTC0 bit 4 TIM0: x101`, `INTC0 bit 21 DSP: x27`), **`WFI: x23,069`**, and SDIO0 `CMD0` card probe!

---

## Current Frontier
At **`step = 55,241,717` (`cycles = 99,977,393`)**, after 101 `TIM0` OS ticks and 735 LZMA decodes, `flash.bin` reaches `0x0000_1C2C`:
- `PC = 0x0000_1C2C`, `LR = 0x0000_78B3`, `SP = 0x0407_EDF0` (`[SP+0x10] = 0x0000_1AC5`)
- `r0 = 0x0000_0008`, `r1 = 0x8B00_0140`, `r2 = 0x8100_3000`, `r3 = 0x8000_00D3`
- `CPSR = 0x2000_00F3`, `T = 1`, `MMU = 1`, `V = 0`
- Framebuffer: red-and-white **itel** boot logo (`20,480 / 20,480` non-black, `77` unique colors)
- Minor non-fatal SDIO0 logs: `off=0x040`, `off=0x048`, and `CMD0` (`card=false`).

Next step: trap `SCI_ASSERT` (`0x0000_1CFC`) directly on entry before it tails into `0x0000_1A86` / `0x0000_1C2C` to identify the exact ThreadX task assertion and advance past the boot logo to the MOCOR home screen.
