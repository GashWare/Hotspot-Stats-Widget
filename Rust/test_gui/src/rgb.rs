#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const ASUS_VID: u16 = 0x0B05;
pub const INPUT_REPORT_ID: u8 = 0x5A;
pub const AURA_REPORT_ID: u8 = 0x5D;

/// Known ASUS ROG / TUF / Zephyrus / Strix / Flow Aura USB HID Product IDs (from G-Helper / asusctl)
pub const AURA_PIDS: &[u16] = &[
    0x19B6, // ROG Strix G15 / G17 / Scar (G513/G713/G533) N-Key Controller
    0x1A30, // ROG Flow / Newer Strix
    0x1866, // ROG Strix / Zephyrus
    0x1869, // ROG Zephyrus
    0x1854, // ROG Strix / TUF
    0x1822, // ROG Older Strix
    0x1837, // ROG
    0x184A, // ROG
    0x183D, // ROG
    0x8502, // ROG
    0x1807, // ROG
    0x17E0, // ROG
    0x1ABE, // ROG 2023+
    0x1B4C, // ROG 2024+
    0x1B6E, // ROG 2024+
    0x1B2C, // ROG
    0x18C6, // ROG Rear Light
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RgbMode {
    // Hardware MCU modes (0x5D 0xB3)
    Static,
    Breathe,
    ColorCycle,
    Rainbow,
    Strobe,
    Star,
    Rain,
    Highlight,
    Laser,
    Ripple,
    Comet,
    Flash,
    // Software reactive & multi-zone modes (0x5D 0xBC direct / live)
    ThemeSync,
    Heatmap,
    AiFuelSync,
    Gradient,
    CustomZones,
    RacingStrobe,
}

impl RgbMode {
    pub fn all() -> &'static [RgbMode] {
        &[
            RgbMode::Static,
            RgbMode::Breathe,
            RgbMode::ColorCycle,
            RgbMode::Rainbow,
            RgbMode::Strobe,
            RgbMode::Star,
            RgbMode::Rain,
            RgbMode::Highlight,
            RgbMode::Laser,
            RgbMode::Ripple,
            RgbMode::Comet,
            RgbMode::Flash,
            RgbMode::ThemeSync,
            RgbMode::Heatmap,
            RgbMode::AiFuelSync,
            RgbMode::Gradient,
            RgbMode::CustomZones,
            RgbMode::RacingStrobe,
        ]
    }

    pub fn label(&self) -> &'static str {
        match self {
            RgbMode::Static => "Static Solid",
            RgbMode::Breathe => "Dual-Color Breathe",
            RgbMode::ColorCycle => "Color Cycle",
            RgbMode::Rainbow => "Rainbow Wave",
            RgbMode::Strobe => "Strobe Flash",
            RgbMode::Star => "Starry Night",
            RgbMode::Rain => "Digital Rain",
            RgbMode::Highlight => "Key Highlight",
            RgbMode::Laser => "Key Laser",
            RgbMode::Ripple => "Key Ripple",
            RgbMode::Comet => "Comet Sweep",
            RgbMode::Flash => "Flash & Dash",
            RgbMode::ThemeSync => "Theme Sync (Auto)",
            RgbMode::Heatmap => "CPU/GPU Heatmap",
            RgbMode::AiFuelSync => "AI Fuel Level",
            RgbMode::Gradient => "Chassis Gradient",
            RgbMode::CustomZones => "Custom 8-Zone",
            RgbMode::RacingStrobe => "Racing Dual-Strobe",
        }
    }

    pub fn is_software_mode(&self) -> bool {
        matches!(
            self,
            RgbMode::ThemeSync
                | RgbMode::Heatmap
                | RgbMode::AiFuelSync
                | RgbMode::Gradient
                | RgbMode::CustomZones
                | RgbMode::RacingStrobe
        )
    }

    pub fn hw_code(&self) -> u8 {
        match self {
            RgbMode::Static => 0x00,
            RgbMode::Breathe => 0x01,
            RgbMode::ColorCycle => 0x02,
            RgbMode::Rainbow => 0x03,
            RgbMode::Star => 0x04,
            RgbMode::Rain => 0x05,
            RgbMode::Highlight => 0x06,
            RgbMode::Laser => 0x07,
            RgbMode::Ripple => 0x08,
            RgbMode::Strobe => 0x0A,
            RgbMode::Comet => 0x0B,
            RgbMode::Flash => 0x0C,
            _ => 0x00,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RgbSpeed {
    Slow,
    Normal,
    Fast,
}

impl RgbSpeed {
    pub fn hw_byte(&self) -> u8 {
        match self {
            RgbSpeed::Slow => 0xE1,
            RgbSpeed::Normal => 0xEB,
            RgbSpeed::Fast => 0xF5,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            RgbSpeed::Slow => "Slow",
            RgbSpeed::Normal => "Normal",
            RgbSpeed::Fast => "Fast",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct RgbPowerZones {
    pub awake_kb: bool,
    pub boot_kb: bool,
    pub sleep_kb: bool,
    pub shutdown_kb: bool,
    pub awake_bar: bool,
    pub boot_bar: bool,
    pub sleep_bar: bool,
    pub shutdown_bar: bool,
    pub awake_logo: bool,
    pub boot_logo: bool,
    pub sleep_logo: bool,
    pub shutdown_logo: bool,
}

impl Default for RgbPowerZones {
    fn default() -> Self {
        Self {
            awake_kb: true,
            boot_kb: true,
            sleep_kb: false,
            shutdown_kb: false,
            awake_bar: true,
            boot_bar: true,
            sleep_bar: false,
            shutdown_bar: false,
            awake_logo: true,
            boot_logo: true,
            sleep_logo: false,
            shutdown_logo: false,
        }
    }
}

fn default_brightness_pct() -> u8 {
    100
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct RgbSettings {
    pub enabled: bool,
    pub mode: RgbMode,
    pub speed: RgbSpeed,
    /// Legacy 0..=3 hardware step (kept in sync with brightness_pct)
    pub brightness: u8,
    /// Smooth 0..=100% brightness slider (scales both hardware step 0..3 and software/direct RGB intensity)
    #[serde(default = "default_brightness_pct")]
    pub brightness_pct: u8,
    /// 0 = Right, 1 = Left
    pub direction: u8,
    pub color1: [u8; 3],
    pub color2: [u8; 3],
    /// 8 independent zones: 0..3 = 4 Keyboard Zones (L->R), 4..7 = 4 Lightbar Segments (L->R)
    pub zones: [[u8; 3]; 8],
    pub power: RgbPowerZones,
    /// Flip lightbar left-to-right mapping (G513 Strix G15 quirk)
    pub g513_lightbar_flip: bool,
}

impl RgbSettings {
    pub fn hw_brightness_level(&self) -> u8 {
        if !self.enabled || self.brightness_pct == 0 {
            0
        } else if self.brightness_pct <= 35 {
            1
        } else if self.brightness_pct <= 70 {
            2
        } else {
            3
        }
    }

    pub fn set_brightness_pct(&mut self, pct: u8) {
        self.brightness_pct = pct.min(100);
        self.enabled = self.brightness_pct > 0;
        self.brightness = self.hw_brightness_level();
    }
}

impl Default for RgbSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: RgbMode::Static,
            speed: RgbSpeed::Normal,
            brightness: 3,
            brightness_pct: 100,
            direction: 0,
            color1: [0, 255, 170],
            color2: [255, 0, 85],
            zones: [
                [255, 20, 60],
                [255, 120, 0],
                [0, 255, 170],
                [0, 170, 255],
                [255, 20, 60],
                [255, 120, 0],
                [0, 255, 170],
                [0, 170, 255],
            ],
            power: RgbPowerZones::default(),
            g513_lightbar_flip: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RgbHardwareInfo {
    pub detected: bool,
    pub device_name: String,
    pub vid: u16,
    pub pid: u16,
    pub is_4zone_strix: bool,
    pub has_lightbar: bool,
    pub aura_path: String,
    pub input_path: String,
    pub aura_feat_len: usize,
    pub input_feat_len: usize,
    pub last_status: String,
}

impl Default for RgbHardwareInfo {
    fn default() -> Self {
        Self {
            detected: false,
            device_name: "Scanning ASUS Aura HID...".to_string(),
            vid: 0,
            pid: 0,
            is_4zone_strix: true,
            has_lightbar: true,
            aura_path: String::new(),
            input_path: String::new(),
            aura_feat_len: 64,
            input_feat_len: 64,
            last_status: "Initializing...".to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RgbLiveTelemetry {
    pub cpu_pct: f32,
    pub gpu_pct: f32,
    pub fuel_pct: f32,
    pub theme_primary: [u8; 3],
    pub theme_secondary: [u8; 3],
}

impl Default for RgbLiveTelemetry {
    fn default() -> Self {
        Self {
            cpu_pct: 0.0,
            gpu_pct: 0.0,
            fuel_pct: 100.0,
            theme_primary: [0, 255, 170],
            theme_secondary: [255, 0, 85],
        }
    }
}

pub struct RgbPreset {
    pub name: &'static str,
    pub mode: RgbMode,
    pub c1: [u8; 3],
    pub c2: [u8; 3],
}

pub const RGB_PRESETS: &[RgbPreset] = &[
    RgbPreset { name: "ROG Crimson", mode: RgbMode::Static, c1: [255, 0, 38], c2: [120, 0, 20] },
    RgbPreset { name: "Cyberpunk", mode: RgbMode::Gradient, c1: [0, 255, 204], c2: [255, 0, 100] },
    RgbPreset { name: "Ferrari Corsa", mode: RgbMode::Breathe, c1: [255, 24, 24], c2: [255, 200, 0] },
    RgbPreset { name: "Matrix VFD", mode: RgbMode::Static, c1: [0, 255, 130], c2: [0, 90, 40] },
    RgbPreset { name: "Synthwave 84", mode: RgbMode::Gradient, c1: [255, 40, 140], c2: [0, 220, 255] },
    RgbPreset { name: "Arctic Ice", mode: RgbMode::Breathe, c1: [140, 230, 255], c2: [20, 90, 255] },
    RgbPreset { name: "Amber Dash", mode: RgbMode::Static, c1: [255, 165, 0], c2: [255, 70, 0] },
    RgbPreset { name: "Stealth White", mode: RgbMode::Static, c1: [235, 242, 255], c2: [120, 130, 145] },
    RgbPreset { name: "Ultraviolet", mode: RgbMode::Breathe, c1: [165, 0, 255], c2: [255, 0, 180] },
    RgbPreset { name: "Rainbow Wave", mode: RgbMode::Rainbow, c1: [255, 0, 0], c2: [0, 0, 255] },
    RgbPreset { name: "Thermal Map", mode: RgbMode::Heatmap, c1: [0, 220, 255], c2: [255, 25, 25] },
    RgbPreset { name: "AI Fuel Sync", mode: RgbMode::AiFuelSync, c1: [0, 255, 160], c2: [255, 30, 30] },
];

pub struct RgbController {
    pub info: Arc<Mutex<RgbHardwareInfo>>,
    pub settings: Arc<Mutex<RgbSettings>>,
    pub telemetry: Arc<Mutex<RgbLiveTelemetry>>,
    pub preview_zones: Arc<Mutex<[[u8; 3]; 8]>>,
    dirty_hw: Arc<Mutex<bool>>,
    dirty_power: Arc<Mutex<bool>>,
    rescan_req: Arc<Mutex<bool>>,
}

impl RgbController {
    pub fn new(initial: RgbSettings) -> Self {
        let info = Arc::new(Mutex::new(RgbHardwareInfo::default()));
        let settings = Arc::new(Mutex::new(initial.clone()));
        let telemetry = Arc::new(Mutex::new(RgbLiveTelemetry::default()));
        let preview_zones = Arc::new(Mutex::new(initial.zones));
        let dirty_hw = Arc::new(Mutex::new(false));
        let dirty_power = Arc::new(Mutex::new(false));
        let rescan_req = Arc::new(Mutex::new(false));

        let info_t = Arc::clone(&info);
        let settings_t = Arc::clone(&settings);
        let telemetry_t = Arc::clone(&telemetry);
        let preview_t = Arc::clone(&preview_zones);
        let dirty_hw_t = Arc::clone(&dirty_hw);
        let dirty_power_t = Arc::clone(&dirty_power);
        let rescan_t = Arc::clone(&rescan_req);

        thread::spawn(move || {
            let mut hw = discover_asus_aura_hid();
            *info_t.lock().unwrap() = hw.clone();

            let start_t = Instant::now();
            let mut direct_initialized = false;
            let mut last_sw_push = Instant::now() - Duration::from_secs(1);

            loop {
                // Handle manual rescan request
                if {
                    let mut r = rescan_t.lock().unwrap();
                    let v = *r;
                    *r = false;
                    v
                } {
                    hw = discover_asus_aura_hid();
                    *info_t.lock().unwrap() = hw.clone();
                    direct_initialized = false;
                }

                let cur_settings = settings_t.lock().unwrap().clone();
                let cur_tel = *telemetry_t.lock().unwrap();
                let elapsed = start_t.elapsed().as_secs_f32();

                // Update live 8-zone preview colors for the UI
                let computed = compute_preview_zones(&cur_settings, &cur_tel, elapsed);
                *preview_t.lock().unwrap() = computed;

                // Apply hardware changes when user modifies settings
                let need_hw = {
                    let mut d = dirty_hw_t.lock().unwrap();
                    let v = *d;
                    *d = false;
                    v
                };
                let need_power = {
                    let mut d = dirty_power_t.lock().unwrap();
                    let v = *d;
                    *d = false;
                    v
                };

                if need_power && hw.detected {
                    let p_msg = build_power_message(&cur_settings.power);
                    let ok = send_hid_feature(&hw.aura_path, &p_msg, hw.aura_feat_len);
                    info_t.lock().unwrap().last_status = if ok {
                        "Power zones updated".to_string()
                    } else {
                        "HID write failed (power)".to_string()
                    };
                }

                if need_hw && hw.detected {
                    let bri = cur_settings.hw_brightness_level();
                    let bri_msg = [INPUT_REPORT_ID, 0xBA, 0xC5, 0xC4, bri];
                    let _ = send_hid_feature(&hw.input_path, &bri_msg, hw.input_feat_len);

                    if cur_settings.enabled && cur_settings.brightness_pct > 0 && !cur_settings.mode.is_software_mode() {
                        direct_initialized = false;
                        // Fine brightness scaling within each hardware step for smooth dimming
                        let scale = (cur_settings.brightness_pct as f32 / 100.0).clamp(0.15, 1.0);
                        let sc1 = scale_rgb(cur_settings.color1, scale);
                        let sc2 = scale_rgb(cur_settings.color2, scale);
                        let aura_msg = build_aura_message(
                            cur_settings.mode,
                            sc1,
                            sc2,
                            cur_settings.speed,
                            cur_settings.direction,
                        );
                        let ok1 = send_hid_feature(&hw.aura_path, &aura_msg, hw.aura_feat_len);
                        let _ = send_hid_feature(&hw.aura_path, &[AURA_REPORT_ID, 0xB5, 0, 0, 0], hw.aura_feat_len);
                        let ok2 = send_hid_feature(&hw.aura_path, &[AURA_REPORT_ID, 0xB4], hw.aura_feat_len);
                        info_t.lock().unwrap().last_status = if ok1 && ok2 {
                            format!("Applied: {}", cur_settings.mode.label())
                        } else {
                            "Applied brightness (Aura busy)".to_string()
                        };
                    } else if cur_settings.enabled && cur_settings.mode.is_software_mode() {
                        // Stream direct 4-zone + lightbar frame immediately
                        apply_direct_frame(&hw, &computed, cur_settings.g513_lightbar_flip, !direct_initialized);
                        direct_initialized = true;
                        last_sw_push = Instant::now();
                        info_t.lock().unwrap().last_status = format!("Live: {}", cur_settings.mode.label());
                    } else {
                        info_t.lock().unwrap().last_status = "RGB Off".to_string();
                    }
                } else if cur_settings.enabled
                    && cur_settings.mode.is_software_mode()
                    && hw.detected
                    && last_sw_push.elapsed() >= Duration::from_millis(85)
                {
                    apply_direct_frame(&hw, &computed, cur_settings.g513_lightbar_flip, !direct_initialized);
                    direct_initialized = true;
                    last_sw_push = Instant::now();
                }

                thread::sleep(Duration::from_millis(45));
            }
        });

        Self {
            info,
            settings,
            telemetry,
            preview_zones,
            dirty_hw,
            dirty_power,
            rescan_req,
        }
    }

    pub fn apply_settings(&self, s: &RgbSettings) {
        *self.settings.lock().unwrap() = s.clone();
        *self.dirty_hw.lock().unwrap() = true;
    }

    pub fn apply_power_zones(&self, s: &RgbSettings) {
        *self.settings.lock().unwrap() = s.clone();
        *self.dirty_power.lock().unwrap() = true;
    }

    pub fn update_telemetry(&self, t: RgbLiveTelemetry) {
        *self.telemetry.lock().unwrap() = t;
    }

    pub fn rescan(&self) {
        *self.rescan_req.lock().unwrap() = true;
    }

    pub fn get_info(&self) -> RgbHardwareInfo {
        self.info.lock().unwrap().clone()
    }

    pub fn get_preview_zones(&self) -> [[u8; 3]; 8] {
        *self.preview_zones.lock().unwrap()
    }
}

// ---------------------------------------------------------------- Protocol Packet Builders (G-Helper / asusctl spec)

fn build_aura_message(mode: RgbMode, c1: [u8; 3], c2: [u8; 3], speed: RgbSpeed, direction: u8) -> [u8; 17] {
    let mut msg = [0u8; 17];
    msg[0] = AURA_REPORT_ID;
    msg[1] = 0xB3;
    msg[2] = 0x00; // Zone 0 = all
    msg[3] = mode.hw_code();
    msg[4] = c1[0];
    msg[5] = c1[1];
    msg[6] = c1[2];
    msg[7] = speed.hw_byte();
    msg[8] = direction;
    msg[9] = if c1 == [0, 0, 0] {
        0xFF
    } else if mode == RgbMode::Breathe {
        0x01
    } else {
        0x00
    };
    msg[10] = c2[0];
    msg[11] = c2[1];
    msg[12] = c2[2];
    msg
}

fn build_power_message(f: &RgbPowerZones) -> [u8; 8] {
    let mut keyb = 0u8;
    let mut bar = 0u8;
    let mut lid = 0u8;
    let mut rear = 0u8;

    if f.boot_logo { keyb |= 1 << 0; }
    if f.boot_kb { keyb |= 1 << 1; }
    if f.awake_logo { keyb |= 1 << 2; }
    if f.awake_kb { keyb |= 1 << 3; }
    if f.sleep_logo { keyb |= 1 << 4; }
    if f.sleep_kb { keyb |= 1 << 5; }
    if f.shutdown_logo { keyb |= 1 << 6; }
    if f.shutdown_kb { keyb |= 1 << 7; }

    if f.awake_bar { bar |= (1 << 0) | (1 << 2); }
    if f.boot_bar { bar |= 1 << 1; }
    if f.sleep_bar { bar |= 1 << 3; }
    if f.shutdown_bar { bar |= 1 << 4; }

    if f.boot_logo { lid |= (1 << 0) | (1 << 4); rear |= (1 << 0) | (1 << 4); }
    if f.awake_logo { lid |= (1 << 1) | (1 << 5); rear |= (1 << 1) | (1 << 5); }
    if f.sleep_logo { lid |= (1 << 2) | (1 << 6); rear |= (1 << 2) | (1 << 6); }
    if f.shutdown_logo { lid |= (1 << 3) | (1 << 7); rear |= (1 << 3) | (1 << 7); }

    [AURA_REPORT_ID, 0xBD, 0x01, keyb, bar, lid, rear, 0xFF]
}

/// Sends a Direct 4-Zone + 6-LED Lightbar packet (0x5D 0xBC) for ROG Strix G15 (G513) & compatible models.
fn apply_direct_frame(hw: &RgbHardwareInfo, zones: &[[u8; 3]; 8], g513_flip: bool, init: bool) {
    if init {
        let mode_flag = if hw.is_4zone_strix { 1u8 } else { 0u8 };
        let _ = send_hid_feature(&hw.aura_path, &[AURA_REPORT_ID, 0xBC, mode_flag], hw.aura_feat_len);
        thread::sleep(Duration::from_millis(30));
    }

    // 4 keyboard zones + 2 padding + 6 lightbar LEDs = 12 triplets = 36 bytes starting at byte 9
    // Matches G-Helper packet4Zone / packet4ZoneFlipped (G513 quirk)
    let map: [usize; 12] = if g513_flip {
        [0, 1, 2, 3, 0, 0, 4, 4, 5, 6, 7, 7]
    } else {
        [0, 1, 2, 3, 0, 0, 7, 7, 6, 5, 4, 4]
    };

    let mut buf = [0u8; 64];
    buf[0] = AURA_REPORT_ID;
    buf[1] = 0xBC;
    buf[2] = 0x00;
    buf[3] = 0x01;
    buf[4] = 0x04;
    buf[5] = 0x00;
    buf[6] = 0x00;
    buf[7] = 0x00;
    buf[8] = 0x00;

    for (idx, &z) in map.iter().enumerate() {
        let c = zones[z.min(7)];
        buf[9 + idx * 3] = c[0];
        buf[9 + idx * 3 + 1] = c[1];
        buf[9 + idx * 3 + 2] = c[2];
    }
    let _ = send_hid_feature(&hw.aura_path, &buf, hw.aura_feat_len);
}

// ---------------------------------------------------------------- Software Effect & Preview Generator

fn scale_rgb(c: [u8; 3], scale: f32) -> [u8; 3] {
    let s = scale.clamp(0.0, 1.0);
    [
        (c[0] as f32 * s).round() as u8,
        (c[1] as f32 * s).round() as u8,
        (c[2] as f32 * s).round() as u8,
    ]
}

fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t) as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t) as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t) as u8,
    ]
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = (h % 1.0 + 1.0) % 1.0 * 6.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = if h < 1.0 {
        (c, x, 0.0)
    } else if h < 2.0 {
        (x, c, 0.0)
    } else if h < 3.0 {
        (0.0, c, x)
    } else if h < 4.0 {
        (0.0, x, c)
    } else if h < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [
        ((r + m) * 255.0) as u8,
        ((g + m) * 255.0) as u8,
        ((b + m) * 255.0) as u8,
    ]
}

fn compute_preview_zones(s: &RgbSettings, tel: &RgbLiveTelemetry, t: f32) -> [[u8; 3]; 8] {
    if !s.enabled || s.brightness_pct == 0 {
        return [[0, 0, 0]; 8];
    }
    let dim = (s.brightness_pct as f32 / 100.0).clamp(0.0, 1.0);
    let raw = compute_raw_zones(s, tel, t);
    let mut out = [[0u8; 3]; 8];
    for i in 0..8 {
        out[i] = scale_rgb(raw[i], dim);
    }
    out
}

fn compute_raw_zones(s: &RgbSettings, tel: &RgbLiveTelemetry, t: f32) -> [[u8; 3]; 8] {

    let spd = match s.speed {
        RgbSpeed::Slow => 0.45,
        RgbSpeed::Normal => 1.0,
        RgbSpeed::Fast => 2.0,
    };
    let dir = if s.direction == 1 { -1.0 } else { 1.0 };

    match s.mode {
        RgbMode::Static | RgbMode::Highlight | RgbMode::Laser | RgbMode::Ripple => [s.color1; 8],
        RgbMode::Breathe => {
            let wave = ((t * spd * 1.4).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            let c = lerp_rgb(s.color2, s.color1, wave);
            [c; 8]
        }
        RgbMode::ColorCycle => {
            let c = hsv_to_rgb(t * spd * 0.12, 1.0, 1.0);
            [c; 8]
        }
        RgbMode::Rainbow => {
            let mut out = [[0u8; 3]; 8];
            for i in 0..4 {
                let h = t * spd * 0.22 * dir + (i as f32) * 0.22;
                let c = hsv_to_rgb(h, 1.0, 1.0);
                out[i] = c;
                out[i + 4] = c;
            }
            out
        }
        RgbMode::Strobe => {
            let on = ((t * spd * 5.0) as i32) % 2 == 0;
            if on { [s.color1; 8] } else { [0, 0, 0].repeat_8() }
        }
        RgbMode::Star | RgbMode::Rain => {
            let mut out = [[0u8; 3]; 8];
            for i in 0..8 {
                let phase = ((t * spd * 2.3 + i as f32 * 1.37).sin() * 0.5 + 0.5).powf(2.2);
                out[i] = lerp_rgb(s.color2, s.color1, phase);
            }
            out
        }
        RgbMode::Comet | RgbMode::Flash => {
            let mut out = [[0u8; 3]; 8];
            let head = ((t * spd * 1.8 * dir).rem_euclid(4.0)) as f32;
            for i in 0..4 {
                let dist = (i as f32 - head).abs().min(4.0 - (i as f32 - head).abs());
                let glow = (1.0 - dist * 0.55).clamp(0.0, 1.0);
                let c = lerp_rgb(s.color2, s.color1, glow);
                out[i] = c;
                out[i + 4] = c;
            }
            out
        }
        RgbMode::ThemeSync => {
            let mut out = [[0u8; 3]; 8];
            for i in 0..4 {
                let f = i as f32 / 3.0;
                out[i] = lerp_rgb(tel.theme_primary, tel.theme_secondary, f * 0.55);
                out[i + 4] = lerp_rgb(tel.theme_secondary, tel.theme_primary, f);
            }
            out
        }
        RgbMode::Heatmap => {
            // Left half reflects CPU load, right half reflects GPU load
            let load_color = |pct: f32| {
                let p = (pct / 100.0).clamp(0.0, 1.0);
                if p < 0.5 {
                    lerp_rgb([0, 220, 255], [255, 185, 0], p * 2.0)
                } else {
                    lerp_rgb([255, 185, 0], [255, 20, 20], (p - 0.5) * 2.0)
                }
            };
            let cpu_c = load_color(tel.cpu_pct);
            let gpu_c = load_color(tel.gpu_pct);
            [cpu_c, cpu_c, gpu_c, gpu_c, cpu_c, cpu_c, gpu_c, gpu_c]
        }
        RgbMode::AiFuelSync => {
            // 4-zone fuel bar across keyboard & lightbar!
            let fuel = tel.fuel_pct.clamp(0.0, 100.0);
            let low = fuel < 15.0;
            let flash = low && ((t * 4.0) as i32 % 2 == 0);
            let mut out = [[0u8; 3]; 8];
            for i in 0..4 {
                let zone_min = i as f32 * 25.0;
                let fill = ((fuel - zone_min) / 25.0).clamp(0.0, 1.0);
                let col = if low {
                    if flash { [255, 15, 15] } else { [90, 15, 0] }
                } else if fuel < 35.0 {
                    lerp_rgb([18, 12, 0], [255, 165, 0], fill)
                } else {
                    lerp_rgb([6, 18, 14], tel.theme_primary, fill)
                };
                out[i] = col;
                out[i + 4] = col;
            }
            out
        }
        RgbMode::Gradient => {
            let mut out = [[0u8; 3]; 8];
            for i in 0..4 {
                let f = i as f32 / 3.0;
                let c = lerp_rgb(s.color1, s.color2, f);
                out[i] = c;
                out[i + 4] = c;
            }
            out
        }
        RgbMode::CustomZones => s.zones,
        RgbMode::RacingStrobe => {
            let left_on = ((t * spd * 4.5) as i32) % 2 == 0;
            let (l, r) = if left_on { (s.color1, s.color2) } else { (s.color2, s.color1) };
            [l, l, r, r, l, l, r, r]
        }
    }
}

trait Repeat8 {
    fn repeat_8(self) -> [[u8; 3]; 8];
}
impl Repeat8 for [u8; 3] {
    fn repeat_8(self) -> [[u8; 3]; 8] {
        [self; 8]
    }
}

// ---------------------------------------------------------------- Native OS USB HID Transport

#[cfg(target_os = "windows")]
mod win_hid {
    use super::*;
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct GUID {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct SP_DEVICE_INTERFACE_DATA {
        cb_size: u32,
        interface_class_guid: GUID,
        flags: u32,
        reserved: usize,
    }

    #[repr(C)]
    struct HIDD_ATTRIBUTES {
        size: u32,
        vendor_id: u16,
        product_id: u16,
        version_number: u16,
    }

    #[repr(C)]
    struct HIDP_CAPS {
        usage: u16,
        usage_page: u16,
        input_report_byte_length: u16,
        output_report_byte_length: u16,
        feature_report_byte_length: u16,
        reserved: [u16; 17],
        number_link_collection_nodes: u16,
        number_input_button_caps: u16,
        number_input_value_caps: u16,
        number_input_data_indices: u16,
        number_output_button_caps: u16,
        number_output_value_caps: u16,
        number_output_data_indices: u16,
        number_feature_button_caps: u16,
        number_feature_value_caps: u16,
        number_feature_data_indices: u16,
    }

    #[link(name = "hid")]
    unsafe extern "system" {
        fn HidD_GetHidGuid(hid_guid: *mut GUID);
        fn HidD_GetAttributes(hid_device: *mut c_void, attributes: *mut HIDD_ATTRIBUTES) -> u8;
        fn HidD_GetPreparsedData(hid_device: *mut c_void, preparsed_data: *mut *mut c_void) -> u8;
        fn HidD_FreePreparsedData(preparsed_data: *mut c_void) -> u8;
        fn HidP_GetCaps(preparsed_data: *mut c_void, capabilities: *mut HIDP_CAPS) -> i32;
        fn HidD_SetFeature(hid_device: *mut c_void, report_buffer: *const c_void, report_buffer_length: u32) -> u8;
        fn HidD_GetFeature(hid_device: *mut c_void, report_buffer: *mut c_void, report_buffer_length: u32) -> u8;
    }

    #[link(name = "setupapi")]
    unsafe extern "system" {
        fn SetupDiGetClassDevsW(
            class_guid: *const GUID,
            enumerator: *const u16,
            hwnd_parent: *mut c_void,
            flags: u32,
        ) -> *mut c_void;
        fn SetupDiEnumDeviceInterfaces(
            device_info_set: *mut c_void,
            device_info_data: *mut c_void,
            interface_class_guid: *const GUID,
            member_index: u32,
            device_interface_data: *mut SP_DEVICE_INTERFACE_DATA,
        ) -> i32;
        fn SetupDiGetDeviceInterfaceDetailW(
            device_info_set: *mut c_void,
            device_interface_data: *mut SP_DEVICE_INTERFACE_DATA,
            device_interface_detail_data: *mut c_void,
            device_interface_detail_data_size: u32,
            required_size: *mut u32,
            device_info_data: *mut c_void,
        ) -> i32;
        fn SetupDiDestroyDeviceInfoList(device_info_set: *mut c_void) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *mut c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: *mut c_void,
        ) -> *mut c_void;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    const DIGCF_PRESENT: u32 = 0x00000002;
    const DIGCF_DEVICEINTERFACE: u32 = 0x00000010;
    const GENERIC_READ: u32 = 0x80000000;
    const GENERIC_WRITE: u32 = 0x40000000;
    const FILE_SHARE_READ: u32 = 0x00000001;
    const FILE_SHARE_WRITE: u32 = 0x00000002;
    const OPEN_EXISTING: u32 = 3;
    const INVALID_HANDLE_VALUE: *mut c_void = -1isize as *mut c_void;
    const HIDP_STATUS_SUCCESS: i32 = 0x00110000;

    fn open_hid(path: &str) -> *mut c_void {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        }
    }

    pub fn send_feature(path: &str, data: &[u8], report_len: usize) -> bool {
        if path.is_empty() || data.is_empty() {
            return false;
        }
        let h = open_hid(path);
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            return false;
        }
        let len = report_len.max(data.len()).max(64);
        let mut buf = vec![0u8; len];
        let copy_len = data.len().min(len);
        buf[..copy_len].copy_from_slice(&data[..copy_len]);
        let ok = unsafe { HidD_SetFeature(h, buf.as_ptr() as *const c_void, len as u32) != 0 };
        unsafe { CloseHandle(h) };
        ok
    }

    pub fn discover() -> RgbHardwareInfo {
        let mut info = RgbHardwareInfo {
            detected: false,
            device_name: "No ASUS Aura HID Found".to_string(),
            last_status: "Preview Mode (No Hardware)".to_string(),
            ..Default::default()
        };

        unsafe {
            let mut guid = GUID { data1: 0, data2: 0, data3: 0, data4: [0; 8] };
            HidD_GetHidGuid(&mut guid);

            let dev_info = SetupDiGetClassDevsW(
                &guid,
                std::ptr::null(),
                std::ptr::null_mut(),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            );
            if dev_info == INVALID_HANDLE_VALUE || dev_info.is_null() {
                return info;
            }

            let mut idx = 0u32;
            loop {
                let mut if_data = SP_DEVICE_INTERFACE_DATA {
                    cb_size: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                    interface_class_guid: guid,
                    flags: 0,
                    reserved: 0,
                };
                if SetupDiEnumDeviceInterfaces(dev_info, std::ptr::null_mut(), &guid, idx, &mut if_data) == 0 {
                    break;
                }
                idx += 1;

                let mut req_size = 0u32;
                SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &mut if_data,
                    std::ptr::null_mut(),
                    0,
                    &mut req_size,
                    std::ptr::null_mut(),
                );
                if req_size < 8 {
                    continue;
                }

                let mut detail_buf = vec![0u8; req_size as usize];
                // On 64-bit Windows, cbSize of SP_DEVICE_INTERFACE_DETAIL_DATA_W is 8; on 32-bit it is 6.
                let cb_size: u32 = if std::mem::size_of::<usize>() == 8 { 8 } else { 6 };
                detail_buf[0..4].copy_from_slice(&cb_size.to_le_bytes());

                if SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &mut if_data,
                    detail_buf.as_mut_ptr() as *mut c_void,
                    req_size,
                    &mut req_size,
                    std::ptr::null_mut(),
                ) == 0
                {
                    continue;
                }

                // DevicePath starts at byte offset 4 as UTF-16 null-terminated string
                let u16_slice = std::slice::from_raw_parts(
                    detail_buf.as_ptr().add(4) as *const u16,
                    (req_size as usize - 4) / 2,
                );
                let end = u16_slice.iter().position(|&c| c == 0).unwrap_or(u16_slice.len());
                let path = String::from_utf16_lossy(&u16_slice[..end]);

                let h = open_hid(&path);
                if h == INVALID_HANDLE_VALUE || h.is_null() {
                    continue;
                }

                let mut attrs = HIDD_ATTRIBUTES {
                    size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
                    vendor_id: 0,
                    product_id: 0,
                    version_number: 0,
                };
                if HidD_GetAttributes(h, &mut attrs) != 0
                    && attrs.vendor_id == ASUS_VID
                    && AURA_PIDS.contains(&attrs.product_id)
                {
                    let mut pp_data: *mut c_void = std::ptr::null_mut();
                    if HidD_GetPreparsedData(h, &mut pp_data) != 0 && !pp_data.is_null() {
                        let mut caps: HIDP_CAPS = std::mem::zeroed();
                        if HidP_GetCaps(pp_data, &mut caps) == HIDP_STATUS_SUCCESS
                            && caps.feature_report_byte_length >= 17
                        {
                            let feat_len = caps.feature_report_byte_length as usize;
                            // Probe Aura Report ID 0x5D (ASUS Vendor Usage Page 0xFF31)
                            let mut probe_aura = vec![0u8; feat_len];
                            probe_aura[0] = AURA_REPORT_ID;
                            probe_aura[1] = 0x05;
                            probe_aura[2] = 0x20;
                            probe_aura[3] = 0x31;
                            probe_aura[4] = 0x00;
                            probe_aura[5] = 0x08;
                            if caps.usage_page == 0xFF31 {
                                if info.aura_path.is_empty()
                                    && HidD_SetFeature(h, probe_aura.as_ptr() as *const c_void, feat_len as u32) != 0
                                {
                                    info.detected = true;
                                    info.vid = attrs.vendor_id;
                                    info.pid = attrs.product_id;
                                    info.aura_path = path.clone();
                                    info.aura_feat_len = feat_len;
                                    // Read back Aura probe descriptor to detect 4-zone vs Per-Key
                                    let mut resp = vec![0u8; feat_len];
                                    resp[0] = AURA_REPORT_ID;
                                    if HidD_GetFeature(h, resp.as_mut_ptr() as *mut c_void, feat_len as u32) != 0 && resp.len() >= 15 {
                                        let type_byte = resp[9];
                                        info.is_4zone_strix = type_byte == 0x02 || type_byte == 0x00;
                                        let feat1 = resp[13];
                                        info.has_lightbar = (feat1 & 0x03) != 0 || attrs.product_id == 0x19B6;
                                    }
                                }
                                // Check if this endpoint also accepts INPUT_REPORT_ID 0x5A (brightness)
                                if info.input_path.is_empty() {
                                    let mut probe_in = vec![0u8; feat_len];
                                    probe_in[0] = INPUT_REPORT_ID;
                                    probe_in[1] = 0x05;
                                    probe_in[2] = 0x20;
                                    probe_in[3] = 0x31;
                                    probe_in[4] = 0x00;
                                    probe_in[5] = 0x08;
                                    if HidD_SetFeature(h, probe_in.as_ptr() as *const c_void, feat_len as u32) != 0 {
                                        info.input_path = path.clone();
                                        info.input_feat_len = feat_len;
                                    }
                                }
                            }
                        }
                        HidD_FreePreparsedData(pp_data);
                    }
                }
                CloseHandle(h);
            }

            SetupDiDestroyDeviceInfoList(dev_info);
        }

        if info.detected {
            if info.input_path.is_empty() {
                info.input_path = info.aura_path.clone();
                info.input_feat_len = info.aura_feat_len;
            }
            let zone_lbl = if info.is_4zone_strix { "4-Zone + Lightbar" } else { "Per-Key Aura" };
            info.device_name = format!("ASUS ROG Aura ({:04X}:{:04X} · {})", info.vid, info.pid, zone_lbl);
            info.last_status = "Hardware Ready".to_string();
        }
        info
    }
}

fn discover_asus_aura_hid() -> RgbHardwareInfo {
    #[cfg(target_os = "windows")]
    {
        win_hid::discover()
    }
    #[cfg(not(target_os = "windows"))]
    {
        RgbHardwareInfo {
            detected: false,
            device_name: "ASUS Aura (Linux hidraw)".to_string(),
            last_status: "Preview Mode".to_string(),
            ..Default::default()
        }
    }
}

fn send_hid_feature(path: &str, data: &[u8], report_len: usize) -> bool {
    #[cfg(target_os = "windows")]
    {
        win_hid::send_feature(path, data, report_len)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (path, data, report_len);
        false
    }
}
