# sc6531e-emu

A standalone, pure-Rust emulator for the **Spreadtrum / UNISOC SC6531E** feature-phone SoC (**ARM926EJ-S**, ARMv5TE + Thumb), targeting the **itel it2163** hardware configuration.

Built completely from scratch with a custom CPU interpreter core — **no Unicorn, no QEMU, no Python bindings**.

---

## Current Capabilities

### Stage 1 — Bare-Metal `fpdoom` Ecosystem (Complete)
- Full chain-boot: **`sdboot1.bin` → `fpmenu.bin` → `fpdoom.bin` / `fpj2me.bin`**
- Runs **`retris.bin`**, **Doom 1** (`fpdoom.bin`), and **J2ME games** via **`fpj2me.bin`** (*Blur Racing*, *Assassin's Creed*, *God of War*, etc.)
- Write-through **FAT32 SDIO0** backing image (`--sd`) so logs, RMS saves, and screenshots persist to disk
- Dynamic **`128×160` ↔ `160×128`** LCD panel geometry with automatic `MADCTL`/LCDC detection and manual overrides
- Real-time wall-clock `SYST_VALUE` pacing in GUI mode, live MIPS/FPS HUD, and orientation-aware D-pad controls

### Stage 2 — Stock MOCOR / ThreadX RTOS (In Progress)
Cold-booting an unmodified 4 MiB **itel it2163** `flash.bin` from the ARM926EJ-S reset vector (`0x0000_0000`, `CPSR = 0x0000_00D3`):
- Enables the **ARM926EJ-S CP15 MMU** (`TTBR = 0x043C_0000`, 1 MiB sections + 2-level coarse/fine pages, Base Restored Abort Model)
- Runs demand-paged **ZIPDEC** hardware LZMA decompression (**`zip_decodes = 2,174`**)
- Emits its first **UART0** HDLC diagnostic frame
- Renders the **full composited MOCOR Home Screen** (`mocor_home_complete.png`: **`00:00`**, **`01/01/2021 FRI`**, **`1/2 Insert SIM`**, **`Menu / Contacts`**, Dual **SIM1/SIM2**, blue **`BT`**, green **battery** over the pink/yellow/green/blue **itel** wallpaper!) plus the official boot logo and colorful animation (`310` colors), driven by real **`LCDC` frame-end IRQs** (`INTC0` bit 22, `104` refreshes)
- Completes Bluetooth/CP2 HCI init over SHM2 (`0xFCA1`, `0x0C03`, `0x1005`, `0x0C33`, ...), releases `Mutex_Stack`, clears AHB DMA channel pause handshakes (`0x2010_1000..=0x2010_1FC0`), and runs `T_P_APP` (`runs = 167+`, idle on `Q_P_APP`)
- Runs assert-free across **`136M+` active steps** (`140 s` simulated) with **`735` IRQs**, **`636` `WFI` idle fast-forwards**, and **`unhandled_mmio = 0`**

**Still WIP (Stage 2):**
- **Live keypad input works end-to-end**: `LSOFT` opens the 3×3 icon Menu (blue theme, `528` colors), `RSOFT` opens Contacts, `DIAL` and digit keys open/drive the dialer ("Enter number"), D-pad navigates — all driven by real `INTC0` bit 12 keypad IRQs through MOCOR's own ISR (`0x0002_7926`), with zero reverts to the boot logo
- Draining `Q_P_LAYER1` (`40 / 40` overflow at `t = 140.04 s` because `T_P_LAYER1` waits on unemulated GSM DSP/TDMA baseband interrupts)
- Audio codec / speaker output
- Live GUI cold-boot polish for stock `flash.bin` (headless `--recon` is the primary Stage 2 bring-up loop)

---

## Architecture & Hardware Map

### CPU Core (`src/cpu/`)
| Component | Details |
| :--- | :--- |
| **ARM926EJ-S Core** | Pure-Rust ARMv5TE + Thumb-1 interpreter (`r0..r15`, banked `USR/SYS/SVC/IRQ/FIQ/ABT/UND` registers & `SPSR`, `BXJ` fallback to `BX`) |
| **Barrel Shifter** | Full ARMv5 shift semantics (`LSL/LSR/ASR/ROR/RRX` imm & reg, `LSR #0 → 32`, `ASR #0 → 32`, inverted borrow on `SUB`/`SBC`) |
| **DSP & ARMv5TE** | `CLZ`, `BLX` imm/reg, `LDRD`/`STRD`, `SMULxy`/`SMLAxy`/`SMLAWy`/`SMULWy`/`SMLALxy`, `QADD`/`QSUB`/`QDADD`/`QDSUB`, unaligned `LDR` rotation |
| **CP15 & MMU** | Main ID `0x4106_9265`, 1 MiB sections, 2-level coarse/fine tables (64 KiB / 4 KiB / 1 KiB), lazily allocated 256-entry direct-mapped TLB (`MMU=0` fast path), high vectors (`V`), `WFI` (`c7, c0, 4`), D-cache test/clean (`Z=1`), Base Restored Data Abort |

### Memory Map & Peripherals (`src/bus/sc6531e.rs`, `src/periph/`)
| Base Address | Peripheral / Region | Model Details |
| :--- | :--- | :--- |
| `0x0000_0000` (alias `0x1000_0000`) | **NOR Flash (XIP)** | 4 MiB read-only XIP window (first 4 MiB loaded from 16 MiB mirrored dumps); NV writes go through SFC in memory only |
| `0x0400_0000` (alias `0x1400_0000`) | **External PSRAM** | 4 MiB shared RAM backing both windows |
| `0x2000_0000` | **SMC** | Static Memory Controller + PSRAM ID probe mode |
| `0x2010_0000` | **AHB DMA** | R/W register backing (`dma_regs`) + channel pause handshake (`0x2010_1000 + ch*0x40`: bit 0 → bit 16 ack) |
| `0x2040_0000` | **Bus Monitor** | R/W register backing (`bus_mon`) |
| `0x2050_0000` | **AHB Clocks** | Clock/power gate R/W registers |
| `0x2070_0000` | **SDIO0** | SDHCI/Spreadtrum SDMA block engine (`CMD0/2/3/6/7/8/9/12/13/16/17/18/24/25/55/ACMD41`) with write-through `--sd` image persistence |
| `0x2080_0000` / `0x6000_0000` | **SPI1 / LCM** | LCM bus & window routed to **GC9106** (`CASET`, `RASET`, `RAMWR`, `MADCTL`, `RDDID`, `RDID4`) |
| `0x20A0_0000` | **SFC** | SPI Flash Controller command engine (`0x9F` JEDEC ID `0xEF4016`, `0x03/0x0B/0x3B/0x6B/0xBB/0xEB` read, `0x02/0x32` in-memory page program, `0x20/0x52/0xD8` erase) |
| `0x20D0_0000` | **LCDC** | Display controller with `IMG0` (`+0x20`) + `OSD1` (`+0x50..+0x68`, RGB565 & ARGB8888 alpha-blended) composition routed through the CAP block (`+0xE0..+0xF0`: capture-to-memory at `CAP_BASE<<2` or stream to panel via SPI1 TXD / LCM window), dynamic `128×160` / `160×128` blit, `bg_color` clearing, and frame-end IRQ (`INTC0` bit 22) |
| `0x20E0_0000` | **ZIPDEC** | Zero-dependency native Rust Spreadtrum `0x5A` LZMA decompressor (direct & windowed modes, `INTC1` bit 13) |
| `0x3000_0000` / `0x3010_0000` | **DSP / BT Shared Memory** | Primary boot-ack (`+0xFE0 → +0xFE4 = 1`) & mailbox (`INTC0` bit 21) + secondary 64 KiB SHM2 window (`0x3010_0320` ready handshake on `0x8B00_2068` bit 26; BT/CP2 HCI TX `0x3010_0400` / RX `0x3010_05F4` with Command Complete reply via `0x8B00_0160` bits 12/13 → `INTC0` bits 29/30) |
| `0x4000_0000` | **Internal SRAM** | 128 KiB (reset SVC stack at `0x4000_2000`, FDL1 at `0x4000_4000`) |
| `0x6900_0000` | **SPI1** | Direct SPI1 register path |
| `0x8000_0000` / `0x8000_1000` | **INTC0 / INTC1** | Dual interrupt controllers with IRQ/FIQ raw, masked, enable, disable, and soft registers |
| `0x8100_0000..=0x8100_3FFF` | **Timers & `SYST`** | `TIM0..TIM5` (`+0x00 LOAD`, `+0x04 VALUE`, `+0x08 CTRL`, `+0x0C INT`) + `0x8100_0024` 23-bit free-running counter + `SYST` alarm (`INTC0` bits 4, 5, 6, 9, 24) |
| `0x8200_0000..=0x8200_23FF` | **ADI / PMIC / EIC / RTC** | Indirect ADI bridge with echoed offset bits `[27:16]`, SC1161 ID `0x1161_A000`, `PWR_PROTECT` (`0x6E7F → 0x8000`), slow-clock cal, ADC (itel VBAT `3338` ≈ 4000 mV), PMIC RTC (`0x1180..=0x11B8`, `ANA_INT_RTC` bit 2), RTC spare, CODEC, PMIC EIC (`PBINT`, `INTC1` bit 4) |
| `0x8200_3000..=0x8200_3FFF` | **AUX Analog** | R/W register backing (`aux_8200_3000`) |
| `0x8300_0000` | **UART0** | TX bytes forwarded to `stderr` |
| `0x8700_0000` | **Keypad** | 5×5 matrix (`(col << 4) | row` in `KPD_KEY_STATUS`, latched per-slot across release/`INT_CLR`), `INT_EN`/`INT_MASK`/`INT_CLR` (write-1-to-clear `INT_RAW` only, re-latching queued edges for fast repeats), automatic `INTC0` bit 12 IRQ |
| `0x8800_0000` | **RF Cal / Control** | R/W backing with ready bits at `0x2038` (bit 0), `0x20CC` (bit 16), `0x20E0` (bits 28 & 24) |
| `0x8900_0000` | **SIM0** | R/W register backing (`sim0_8900`) |
| `0x8A00_0000` | **GPIO** | Multi-bank `DATA`/`DMSK`/`DIR`/`IEV`/`IE`/`RIS`/`MIS`/`IC` |
| `0x8A00_1000` | **Digital EIC** | Active-low headset detect default high (`1 << 1`), wired to `INTC0` bit 11 |
| `0x8A00_2000` | **AUX (`0x8A00_2xxx`)** | R/W register backing (`aux_8a00_2000`) |
| `0x8B00_0000` | **AON APB / GR** | Chip ID (`0x3632_0000`, `0x5343_3635`, `0x0000_0001`), SET/CLR aliases, power-domain `0x274 → 0x278` handshake, DSP INT status/clear (`0x140`/`0x160`) |
| `0x8C00_0000` | **Pinmux** | R/W register backing |
| `0x8D00_0000` / `0x8D20_0000` | **AFE / Clock Gen** | R/W register backing |
| `0x8F00_0000` | **System Misc** | R/W register backing (`sys_8f00`) |
| `0x9000_0000` | **USB UDC** | R/W stub |

---

## Build & Test

Requires Rust (2024 edition) with cached offline dependencies (`eframe`/`egui` 0.27.2; `serde`/`serde_json` for optional dev tests).

```bash
# Run the full test suite (71 unit & integration tests)
cargo test --offline

# Build the optimized release binary
cargo build --offline --release
```

`tests/single_step.rs` also includes an optional **SingleStepTests/ARM7TDMI** harness that runs automatically if JSON test vectors are placed locally and gracefully skips otherwise.

---

## Usage

### CLI Flags (from `src/main.rs`)
| Flag | Description |
| :--- | :--- |
| `--bin <path>` | Load a bare-metal payload binary (`retris.bin`, `sdboot1.bin`, `fpj2me.bin`, etc.) |
| `--load-addr <hex>` | Payload load address (default `0x14000000`) |
| `--entry <hex>` | Entry PC (defaults to `--load-addr` with `--bin`, or `0x00000000` with `--flash` only) |
| `--flash <path>` | Load a 4 MiB (or first 4 MiB of a 16 MiB mirrored) NOR flash dump |
| `--sd <path>` | Attach a FAT32 SD card image to SDIO0 (write-through persistence) |
| `--headless` | Run without opening a GUI window |
| `--recon` | Headless diagnostic mode: logs CP15 accesses, deduplicated unhandled MMIO, exception vectors, and hottest PCs |
| `--steps <N>` | Instruction limit for `--headless` / `--recon` (default `100000`) |
| `--stop-pc <hex>` | Stop headless execution on hitting a specific PC and dump `LR`, `SP`, `r0..r3`, `CPSR` |
| `--dump-fb <out.ppm>` | Save the final framebuffer as a binary PPM image |

### Examples

**Stage 1 — Chain-boot `sdboot1` → `fpmenu` → Doom 1 / `fpj2me` (GUI):**
```bash
cargo run --offline --release -- \
  --bin /path/to/sdboot1.bin \
  --flash /path/to/flash.bin \
  --sd /path/to/fpdoom_sd.img
```

**Stage 2 — Cold-boot stock `flash.bin` (Headless Recon):**
```bash
./target/release/sc6531e-emu \
  --flash /path/to/flash.bin \
  --recon \
  --steps 150000000 \
  --dump-fb /tmp/flash_recon.ppm
```

### GUI Controls
| Input | Action |
| :--- | :--- |
| `Arrow Keys` | D-pad (auto-rotated to match screen & `MADCTL` orientation) |
| `Enter` | Center / OK |
| `Z` / `X` | Left Soft / Right Soft |
| `C` | Dial / Call |
| `0`–`9` | Numeric keypad |
| `F2` | Cycle `Rotate` (`0°` / `90° CW` / `180°` / `90° CCW`) |
| `F3` | Cycle `Layout` (`Auto` / `128×160` / `160×128`) |
| `F4` | Cycle `KeyRot` (`Auto` / `0°` / `90° CW` / `180°` / `90° CCW`) |
| HUD `Keys` button | Cycle key sensitivity (`Normal` / `Slow (Menu)` / `Tap Only`) |

---

## Legal & Credits

- **No proprietary firmware, ROMs, WADs, or JARs are included** in this repository. Users must supply their own firmware dumps and game files.
- **Hardware References:**
  - [`ilyakurdyukov/fpdoom`](https://github.com/ilyakurdyukov/fpdoom) & `spreadtrum_flash` for bare-metal SC6531E bring-up, timer/SPI/LCDC behavior, and test payloads.
  - [`rohit746/nokia105-emu`](https://github.com/rohit746/nokia105-emu) for SC6531E PMIC, ADI, SFC, DSP, EIC, and cold-boot register documentation (read-only reference).
- Licensed under the GNU's Not Unix Not Unix Not Unix Not Unix Affero General Public License v3. 
