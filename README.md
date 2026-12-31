# 🏎️ Hotspot Stats Widget (NetMonitor)

<p align="center">
  <img src="Rust/app_icon.ico" width="96" height="96" alt="Hotspot Stats Widget Logo" />
</p>

<p align="center">
  <b>High-performance desktop system monitor, Windows Mobile Hotspot manager, and real-time AI Model Quota cockpit written in Rust using <code>eframe</code> and <code>egui</code>.</b>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Language-Rust-orange?style=flat-square&logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/GUI-Eframe%20%2F%20Egui%200.35-blue?style=flat-square" alt="egui" />
  <img src="https://img.shields.io/badge/Platform-Windows%20%7C%20Linux-brightgreen?style=flat-square&logo=windows" alt="Platform" />
  <img src="https://img.shields.io/badge/License-MIT-lightgrey?style=flat-square" alt="License" />
</p>

---

## 🌟 Overview

**Hotspot Stats Widget** is a lightweight, zero-latency desktop monitor designed for power users, developers, and hardware enthusiasts. Originally conceived as a Python/Tkinter tool, it has been completely re-engineered in pure Rust to provide sub-millisecond rendering, hardware GPU acceleration, multi-adapter network management, packet-level traffic sniffing, and real-time AI quota tracking styled after classic automotive instrument clusters.

---

## 🚀 Key Features

### 1. 🏎️ Antigravity AI Model Quota ("AI Fuel Gauges")
- **Real-Time Quota Telemetry**: Queries the local Antigravity Language Server in real-time (`RetrieveUserQuotaSummary`) over high-efficiency HTTP/1.1 RPC.
- **Dual Tank Cockpit Architecture**:
  - **⚡ 5-Hour Sprint Tank**: Tracks the immediate 5-hour rolling demand window with exact percentage remaining and live reset countdown (e.g., `⏱ 4h 34m`).
  - **⛽ Weekly Reserve Tank**: Tracks total tier weekly capacity with percentage remaining and reset duration (e.g., `⏱ 4d 21h`).
  - **🤖 Claude & GPT Models (3P)**: Sub-gauge tracking third-party model limits.
- **6 Swappable AI Fuel Tank Gauge Styles** (Right-click the AI Fuel Tank → **AI Fuel Gauge Style**):
  - **Theme-Matched Dash (Auto)**: Automatically adapts to Ferrari dials, C4 Corvette LCD wedges, Nissan 300ZX ladders, or Classic chambers.
  - **Twin Analog Fuel Dials**: Dual sweeping semicircular needles with `E 1/4 1/2 3/4 F` ticks and left-side red reserve zone.
  - **Digital Segmented LCD Bars**: Multi-segment horizontal LCD blocks with digital readouts.
  - **Twin Vertical Fuel Cells**: Sight-glass fuel tubes with liquid meniscus, quarter-tank graduations, and reserve tint.
  - **Minimalist Ring Gauges**: Circular progress rings with centered percentages and low-fuel alert dot.
  - **Cockpit HUD Telemetry**: Avionics split-bar HUD with hatched 15% reserve zone, white caret pointer, and `LOW FUEL` annunciator.
- **Low Fuel Warning Lamp**: Automatically illuminates and pulses when capacity drops below 15% (never flashes redline when full at 100%).
- **Zero-Config Auto-Discovery**: Automatically detects active language server ports and CSRF tokens from environment variables, daemon state files (`~/.gemini/antigravity/daemon/hub_*.json`), or cached bridges.

### 2. 📊 Hardware & System Telemetry
- **CPU & RAM**: Real-time load percentage, clock frequency (GHz), core counts, package temperatures, and top consumer processes.
- **CPU & GPU Temperature Gauges + Universal Fan Speed Controllers**: Dedicated 2-column thermal & cooling module (`temps`) placing live **CPU Fan** and **GPU Fan** controllers (live RPM / duty % readout, **`AUTO`** checkbox, and manual override slider) directly underneath each respective temperature gauge (6 theme-matched styles, `°C`/`°F` switching, plus taskbar `CPU°`/`GPU°` dials). Multi-vendor backend chain works out-of-the-box across hardware:
  - **Windows**: Tier 1 native ASUS `\\.\ATKACPI` (ROG / TUF / Zenbook / VivoBook CPU+GPU EC control), Tier 2 dynamic NVIDIA `nvml.dll` (desktop NVIDIA GPU fan control on any PC brand), Tier 3 optional `LibreHardwareMonitor` / `OpenHardwareMonitor` WMI RPM telemetry bridge.
  - **Linux**: Multi-`hwmon` independent channel pairing (motherboard Super I/O `nct*`/`it87*` + laptop ECs `asus-nb-wmi`/`thinkpad`/`dell_smm` + GPU `amdgpu`/`nouveau`) plus dynamic `libnvidia-ml.so.1` NVML GPU fan control.
  - **Dual-Layer Thermal Safety Floor**: Both UI slider lock zone + hardware EC curve guard prevent fans from spinning dangerously slowly when temperatures rise and automatically restore System Auto on exit.
- **Automated Memory Optimizer**: Built-in `Clean Working Set RAM` engine that safely trims unused process working sets on-demand, on a scheduled interval (e.g., every 15m), or automatically when RAM crosses a threshold (e.g., $\ge 80\%$).
- **GPU & Dedicated VRAM**: Direct 3D engine utilization percentage, GPU temperatures, and dedicated video RAM tracking with hardware OpenGL acceleration.
- **SWAP & Storage**: Page file memory monitoring, disk capacity, and real-time system uptime counter.
- **True Dynamic Polling & 60 FPS Fluidity**: Backend telemetry (`StatsCollector`) dynamically scales to your chosen interval (`100ms` / `250ms` / `500ms` / `1000ms`) with frame-rate-independent exponential smoothing across all line, block, dash, dual-metric network, and taskbar gauges.

### 3. 📡 Network Throughput & Packet Inspector
- **Throughput Metrics**: Live Download and Upload speeds with fluid animated graphs, peak hold indicators, and session data counters.
- **Hotspot Traffic Isolation**: Toggle between whole-system bandwidth and dedicated hotspot client bandwidth.
- **Packet Sniffer & Inspection**: Low-level packet capture via Npcap / libpcap directly on the virtual Wi-Fi Direct adapter.
- **Integrated DNS/IP Blocker**: Block unwanted telemetry, tracking, and advertising domains before they touch your network.

### 4. 🛜 Windows Mobile Hotspot Management
- **One-Click Hotspot Activation**: Toggle the Windows Mobile Hotspot with automated administrative elevation when required.
- **Multi-Adapter Smart Switching**: Automatically identifies existing internet connections and binds the hotspot to the optimal secondary wireless adapter.
- **Auto Max Throughput & 5 GHz**: Automatically configures high-throughput 802.11ac/ax Wi-Fi Direct settings and disables power-saving sleep timeouts.
- **Client Discovery & Port Scanner**: Scans connected client devices, reveals hostnames/MACs, and runs non-destructive port scans.

### 5. 🎧 Bluetooth Device Hub
- Real-time Bluetooth adapter status, device discovery, signal RSSI meters, battery percentages, and pairing states.
- Clean connection toggling for wireless headphones and input peripherals.

### 6. 🌈 ASUS ROG Aura RGB LED Controller
- **Native USB HID Driver (`rgb.rs`)**: Communicates directly with ASUS ROG/TUF/Zephyrus/Strix Aura HID controllers (`VID 0x0B05`, including **ROG Strix G15 G513 `PID 0x19B6`**) using the open-source G-Helper / `asusctl` HID protocol (`0x5D 0xB3` hardware effects, `0x5D 0xBC` direct 4-zone + 6-LED chassis lightbar streaming, `0x5A 0xBA` brightness, and `0x5D 0xBD` power-state zones) — zero Armoury Crate or external services required.
- **18 Lighting Modes**:
  - **12 Hardware MCU Modes**: Static, Dual-Color Breathe, Color Cycle, Rainbow Wave, Strobe, Starry Night, Digital Rain, Key Highlight, Key Laser, Key Ripple, Comet Sweep, Flash & Dash.
  - **6 Live Telemetry & Multi-Zone Modes**: Theme Sync (auto-matches your active NetMonitor theme), CPU/GPU Heatmap, AI Fuel Level Sync (turns keyboard & lightbar into a live Antigravity quota bar), Chassis Gradient, Custom 8-Zone Studio, and Racing Dual-Strobe.
- **Full RGB Aura Studio & Smooth Brightness Slider**: Continuous `0–100%` brightness slider (inside the main RGB card, right-click menu, and Studio), 10 one-click quick preset chips, 12 pro presets, independent 8-zone color pickers (4 Keyboard Zones + 4 Lightbar Segments with G513 L→R flip support), speed, direction, and Awake/Boot/Sleep/Shutdown power-zone matrix.
- **Modular Widget**: Toggle on/off from **Visible Graphs & Modules**, **Settings**, or by right-clicking any empty space on the main widget bar.

### 7. ☀️ Dual Screen & RGB Brightness Bar Sliders
- **Toggleable Brightness Module (`brightness`)**: Dedicated, show/hide bar widget on the main desktop dashboard with quick-drag sliders for both **Screen Backlight** and **RGB LED** brightness.
- **Darker Than Dark Screen Dimming**: Single continuous Screen slider spans hardware WMI backlight (`0%` to `100%`) seamlessly down into **Darker Than Dark** (`-1%` to `-90%`) software overlay dimming for ultra-low-light night comfort.

### 8. 📌 Unified Taskbar Instrument Cluster
- An independent, always-on-top stadium-pill cockpit binnacle (physically region-clipped with Win32 `CreateRoundRectRgn` for crisp rounded edges with zero boxy corners) docked directly above the Windows taskbar.
- **Fluid 240° Circular Dials**: Smoothly damped ~60 FPS analog needles with backlit phosphor glow, machined bezels, and floating digital readouts for **CPU**, **RAM**, **GPU**, **VRAM**, **DL**, **UL**, **FUEL** (with inverted low-fuel reserve warning on the left), plus optional **CPU°** and **GPU°** thermal dials.
- **Per-Gauge Right-Click Menus**: Right-clicking any individual dial in the taskbar cluster opens a dedicated menu for that exact gauge — including **Model Group** (`Gemini`, `Claude / GPT`, `All Models`) and **Gauge Metric** (`Lowest`, `Highest`, `Average`, `5h Sprint`, `Weekly`) on the `FUEL` dial, `°C`/`°F` and visibility on `CPU°`/`GPU°`, RAM purging & auto-clean on `RAM`, and traffic controls on `DL`/`UL`.
- **Per-Widget & Empty-Space Menus**: Right-clicking any module or graph on the main widget shows only options specific to that widget, while right-clicking empty space opens a direct **Show / Hide Widgets** toggle menu.

---

## 🎨 Theme Engine

The widget includes several authentic automotive, vintage computing, and cyberpunk themes:

| Theme | Inspiration / Visual Aesthetic |
|---|---|
| **🏎️ Nissan 300ZX** | Z31 digital electronic dashboard with dual horizontal segmented ladders |
| **🏎️ Ferrari Dash** | High-contrast racing tachometer, analog sweeping needle gauges, shift lights |
| **🏎️ Corvette Red** | 1980s C4 Corvette digital cockpit, 7-segment digits, ascending LCD wedges |
| **⚡ Retro Amber** | 1980s CRT digital dashboard with warm monochrome phosphor glow |
| **📟 VFD Green** | Vacuum Fluorescent Display (Subaru XT / retro mint green phosphor) |
| **🌐 Cyberpunk Neon** | High-energy neon cyan, magenta, and electric yellow grid styling |
| **🌧️ Matrix** | Animated falling digital rain reacting dynamically to system load |
| **🕶️ Stealth OLED** | Minimalist gunmetal and ice white for dark desktop environments |

---

## 🛠️ Architecture & Tech Stack

```
Stats Widget/
├── Rust/
│   ├── test_gui/
│   │   ├── src/
│   │   │   ├── main.rs          # Application entrypoint, event loop & UI frames
│   │   │   ├── quota.rs         # Antigravity Language Server RPC & quota poller
│   │   │   ├── skins.rs         # Automotive gauge renderers & theme skins
│   │   │   ├── stats.rs         # Hardware metrics (CPU, RAM, GPU, VRAM, Net)
│   │   │   ├── fan.rs           # Multi-vendor fan controller (ASUS ATKACPI, NVIDIA NVML, LHM WMI, Linux hwmon) & safety floor
│   │   │   ├── hotspot.rs       # WinRT Windows Mobile Hotspot manager
│   │   │   ├── bluetooth.rs     # Bluetooth device manager & WinRT APIs
│   │   │   ├── traffic.rs       # Npcap packet capture & firewall blocker
│   │   │   ├── memclean.rs      # Working set memory trimmer
│   │   │   ├── graph.rs         # Fluid line & tachometer graph engine
│   │   │   ├── window_fx.rs     # Win32 window docking, blur & topmost pinning
│   │   │   └── config.rs        # Serialization & runtime preferences
│   │   └── Cargo.toml           # Crate manifest & dependencies
├── PowerShell/                  # Diagnostic, tethering, and WinRT scripts
├── Python/                      # Original Python / Tkinter prototype implementation
├── Batch/                       # Build & startup automation batch files
└── Shell/                       # Linux cross-platform compilation scripts
```

- **GUI Framework**: `eframe` / `egui 0.35` (Immediate-mode GUI with OpenGL hardware acceleration).
- **System Telemetry**: `sysinfo 0.38` & Win32 Performance Counters.
- **Packet Capture**: `pcap` / native Npcap DLL bindings.
- **Windows Runtime**: WinRT APIs (`Windows.Networking.NetworkOperators`, `Windows.Devices.Bluetooth`).

---

## 💻 Building & Installation

### Prerequisites
1. **Rust Toolchain**: Install via [rustup.rs](https://rustup.rs/).
2. **C++ Build Tools**: Visual Studio Build Tools with Windows SDK (for MSVC target).
3. **Npcap**: [Npcap SDK](https://npcap.com/) (optional, required only for raw packet sniffing).

### Compilation

#### Windows (Release Build)
```powershell
cd Rust\test_gui
cargo build --release
```
The optimized executable will be located at `Rust\test_gui\target\release\hotspot_stats_widget.exe`.

#### Linux Cross-Compilation Check
```bash
cargo check --target x86_64-unknown-linux-gnu
```

---

## ⚙️ Configuration

The widget automatically saves its state to `widget_config.json` upon exit or modification. An example configuration template is available in [`widget_config.example.json`](widget_config.example.json):

```json
{
  "theme": "nissan_300zx",
  "show_model_quota": true,
  "quota_graph_style": "dash",
  "show_taskbar_gauges": true,
  "auto_clean_ram_interval_enabled": false,
  "auto_clean_ram_threshold_enabled": true,
  "auto_clean_ram_threshold_pct": 80
}
```

- **Module Reordering**: Right-click any module and select **Unlock Drag & Drop** (or hold <kbd>Alt</kbd>) to drag modules into your preferred order.
- **Module Resizing**: Drag the bottom border handle of any module vertically to customize its height.

---

## 📄 License

This project is licensed under the [MIT License](LICENSE).
