#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct FanControlDesired {
    pub cpu_auto: bool,
    pub cpu_manual_pct: u8,
    pub gpu_auto: bool,
    pub gpu_manual_pct: u8,
    pub cpu_temp_c: f32,
    pub gpu_temp_c: f32,
}

impl Default for FanControlDesired {
    fn default() -> Self {
        Self {
            cpu_auto: true,
            cpu_manual_pct: 50,
            gpu_auto: true,
            gpu_manual_pct: 50,
            cpu_temp_c: 0.0,
            gpu_temp_c: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FanTelemetry {
    pub backend_name: String,
    pub supported: bool,
    pub cpu_rpm: u32,
    pub gpu_rpm: u32,
    pub cpu_effective_pct: u8,
    pub gpu_effective_pct: u8,
    pub cpu_safe_min_pct: u8,
    pub gpu_safe_min_pct: u8,
    pub cpu_safety_clamped: bool,
    pub gpu_safety_clamped: bool,
    pub last_status: String,
}

impl Default for FanTelemetry {
    fn default() -> Self {
        Self {
            backend_name: "Detecting...".to_string(),
            supported: false,
            cpu_rpm: 0,
            gpu_rpm: 0,
            cpu_effective_pct: 0,
            gpu_effective_pct: 0,
            cpu_safe_min_pct: 0,
            gpu_safe_min_pct: 0,
            cpu_safety_clamped: false,
            gpu_safety_clamped: false,
            last_status: "Initializing".to_string(),
        }
    }
}

/// Thermal safety floor for CPU fan duty (0..=100%).
/// Prevents manual override from spinning fans dangerously slowly when hot.
pub fn min_safe_cpu_fan_pct(temp_c: f32) -> u8 {
    if temp_c <= 1.0 {
        // Sensor unavailable fail-safe: never allow 0% stall when blind
        return 35;
    }
    let pct = if temp_c < 55.0 {
        0.0
    } else if temp_c < 65.0 {
        20.0 + ((temp_c - 55.0) / 10.0) * 15.0
    } else if temp_c < 75.0 {
        35.0 + ((temp_c - 65.0) / 10.0) * 20.0
    } else if temp_c < 82.0 {
        55.0 + ((temp_c - 75.0) / 7.0) * 17.0
    } else if temp_c < 90.0 {
        72.0 + ((temp_c - 82.0) / 8.0) * 18.0
    } else {
        100.0
    };
    pct.round().clamp(0.0, 100.0) as u8
}

/// Thermal safety floor for GPU fan duty (0..=100%).
/// Slightly stricter than CPU because laptop GPUs throttle around ~86-87°C.
pub fn min_safe_gpu_fan_pct(temp_c: f32) -> u8 {
    if temp_c <= 1.0 {
        return 35;
    }
    let pct = if temp_c < 50.0 {
        0.0
    } else if temp_c < 60.0 {
        20.0 + ((temp_c - 50.0) / 10.0) * 15.0
    } else if temp_c < 70.0 {
        35.0 + ((temp_c - 60.0) / 10.0) * 20.0
    } else if temp_c < 78.0 {
        55.0 + ((temp_c - 70.0) / 8.0) * 20.0
    } else if temp_c < 84.0 {
        75.0 + ((temp_c - 78.0) / 6.0) * 17.0
    } else {
        100.0
    };
    pct.round().clamp(0.0, 100.0) as u8
}

/// Computes `(effective_pct, min_safe_pct, was_clamped)` for a requested manual speed.
pub fn effective_fan_pct(requested_pct: u8, temp_c: f32, is_gpu: bool) -> (u8, u8, bool) {
    let req = requested_pct.min(100);
    let safe = if is_gpu {
        min_safe_gpu_fan_pct(temp_c)
    } else {
        min_safe_cpu_fan_pct(temp_c)
    };
    let eff = req.max(safe);
    (eff, safe, req < safe)
}

/// Builds a monotonically non-decreasing 16-byte ASUS ATKACPI fan curve:
/// `[t0..t7 (deg C), p0..p7 (duty 0..100%)]`.
/// Hardware defense-in-depth: high-temperature points ALWAYS ramp up inside the EC itself
/// even if userspace software stops responding.
pub fn build_safe_ec_curve(effective_pct: u8, is_gpu: bool) -> [u8; 16] {
    let temps: [u8; 8] = if is_gpu {
        [30, 45, 50, 60, 70, 78, 84, 88]
    } else {
        [30, 45, 55, 65, 75, 82, 88, 92]
    };
    let mut curve = [0u8; 16];
    let mut prev = 0u8;
    for i in 0..8 {
        curve[i] = temps[i];
        let floor = if is_gpu {
            min_safe_gpu_fan_pct(temps[i] as f32)
        } else {
            min_safe_cpu_fan_pct(temps[i] as f32)
        };
        let mut duty = effective_pct.max(floor).min(100);
        if i == 7 {
            duty = 100;
        }
        if duty < prev {
            duty = prev;
        }
        prev = duty;
        curve[8 + i] = duty;
    }
    curve
}

fn default_factory_curve(is_gpu: bool) -> [u8; 16] {
    if is_gpu {
        [40, 55, 62, 66, 70, 74, 78, 98, 1, 12, 20, 23, 32, 44, 51, 63]
    } else {
        [40, 55, 62, 66, 70, 74, 78, 98, 1, 13, 18, 24, 32, 41, 52, 58]
    }
}

fn is_valid_ec_curve(c: &[u8; 16]) -> bool {
    c[0] >= 20 && c[7] <= 105 && c[7] >= c[0] && c[15] >= 10 && c[15] <= 100
}

pub struct FanController {
    desired: Arc<Mutex<FanControlDesired>>,
    telemetry: Arc<Mutex<FanTelemetry>>,
    dirty: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl FanController {
    pub fn new(cpu_auto: bool, cpu_manual_pct: u8, gpu_auto: bool, gpu_manual_pct: u8) -> Self {
        let desired = Arc::new(Mutex::new(FanControlDesired {
            cpu_auto,
            cpu_manual_pct: cpu_manual_pct.min(100),
            gpu_auto,
            gpu_manual_pct: gpu_manual_pct.min(100),
            cpu_temp_c: 0.0,
            gpu_temp_c: 0.0,
        }));
        let telemetry = Arc::new(Mutex::new(FanTelemetry::default()));
        let dirty = Arc::new(AtomicBool::new(!cpu_auto || !gpu_auto));
        let stop = Arc::new(AtomicBool::new(false));

        let d_clone = Arc::clone(&desired);
        let t_clone = Arc::clone(&telemetry);
        let dirty_clone = Arc::clone(&dirty);
        let stop_clone = Arc::clone(&stop);

        thread::spawn(move || {
            worker_loop(d_clone, t_clone, dirty_clone, stop_clone);
        });

        Self {
            desired,
            telemetry,
            dirty,
            stop,
        }
    }

    pub fn update_controls(
        &self,
        cpu_auto: bool,
        cpu_manual_pct: u8,
        gpu_auto: bool,
        gpu_manual_pct: u8,
    ) {
        let mut d = self.desired.lock().unwrap();
        let cpu_p = cpu_manual_pct.min(100);
        let gpu_p = gpu_manual_pct.min(100);
        if d.cpu_auto != cpu_auto
            || d.cpu_manual_pct != cpu_p
            || d.gpu_auto != gpu_auto
            || d.gpu_manual_pct != gpu_p
        {
            d.cpu_auto = cpu_auto;
            d.cpu_manual_pct = cpu_p;
            d.gpu_auto = gpu_auto;
            d.gpu_manual_pct = gpu_p;
            self.dirty.store(true, Ordering::Release);
        }
    }

    pub fn update_temps(&self, cpu_temp_c: f32, gpu_temp_c: f32) {
        let mut d = self.desired.lock().unwrap();
        d.cpu_temp_c = cpu_temp_c;
        d.gpu_temp_c = gpu_temp_c;
    }

    pub fn get_telemetry(&self) -> FanTelemetry {
        self.telemetry.lock().unwrap().clone()
    }
}

impl Drop for FanController {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Best-effort quick restore to Auto on exit if manual mode was active
        let mut d = self.desired.lock().unwrap();
        if !d.cpu_auto || !d.gpu_auto {
            d.cpu_auto = true;
            d.gpu_auto = true;
            self.dirty.store(true, Ordering::Release);
        }
    }
}

// =========================================================================
// Windows Native ASUS ATKACPI Kernel Driver Backend (Zero External Services)
// =========================================================================

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::ffi::c_void;

    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const OPEN_EXISTING: u32 = 3;
    const INVALID_HANDLE_VALUE: isize = -1;

    const IOCTL_ATKACPI: u32 = 0x0022_240C;
    const METHOD_DSTS: u32 = 0x5354_5344; // "DSTS"
    const METHOD_DEVS: u32 = 0x5356_4544; // "DEVS"

    const DEV_CPU_FAN_RPM: u32 = 0x0011_0013;
    const DEV_GPU_FAN_RPM: u32 = 0x0011_0014;
    const DEV_CPU_FAN_CURVE: u32 = 0x0011_0024;
    const DEV_GPU_FAN_CURVE: u32 = 0x0011_0025;
    const DEV_PERF_MODE: u32 = 0x0012_0075;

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

        fn DeviceIoControl(
            h_device: *mut c_void,
            dw_io_control_code: u32,
            lp_in_buffer: *const c_void,
            n_in_buffer_size: u32,
            lp_out_buffer: *mut c_void,
            n_out_buffer_size: u32,
            lp_bytes_returned: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;

        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    pub struct HardwareFanBackend {
        handle: *mut c_void,
        pub name: String,
        pub supported: bool,
        factory_cpu_curve: [u8; 16],
        factory_gpu_curve: [u8; 16],
        initial_perf_mode: u32,
    }

    impl HardwareFanBackend {
        pub fn open() -> Self {
            let path: Vec<u16> = "\\\\.\\ATKACPI\0".encode_utf16().collect();
            let handle = unsafe {
                CreateFileW(
                    path.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    std::ptr::null_mut(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            };

            if handle.is_null() || handle as isize == INVALID_HANDLE_VALUE {
                return Self {
                    handle: std::ptr::null_mut(),
                    name: "No EC Interface".to_string(),
                    supported: false,
                    factory_cpu_curve: default_factory_curve(false),
                    factory_gpu_curve: default_factory_curve(true),
                    initial_perf_mode: 0,
                };
            }

            let mut me = Self {
                handle,
                name: "ASUS ROG ATKACPI".to_string(),
                supported: true,
                factory_cpu_curve: default_factory_curve(false),
                factory_gpu_curve: default_factory_curve(true),
                initial_perf_mode: 0,
            };

            // Capture factory curves and thermal profile once at startup
            if let Some(c) = me.dsts_16(DEV_CPU_FAN_CURVE, 0) {
                if is_valid_ec_curve(&c) {
                    me.factory_cpu_curve = c;
                }
            }
            if let Some(g) = me.dsts_16(DEV_GPU_FAN_CURVE, 0) {
                if is_valid_ec_curve(&g) {
                    me.factory_gpu_curve = g;
                }
            }
            if let Some(m) = me.dsts_u32(DEV_PERF_MODE, 0) {
                me.initial_perf_mode = m & 0xFF;
            }
            me
        }

        fn ioctl(&self, in_buf: &[u8]) -> Option<[u8; 16]> {
            if !self.supported || self.handle.is_null() {
                return None;
            }
            let mut out_buf = [0u8; 16];
            let mut returned: u32 = 0;
            let ok = unsafe {
                DeviceIoControl(
                    self.handle,
                    IOCTL_ATKACPI,
                    in_buf.as_ptr() as *const c_void,
                    in_buf.len() as u32,
                    out_buf.as_mut_ptr() as *mut c_void,
                    out_buf.len() as u32,
                    &mut returned,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 {
                Some(out_buf)
            } else {
                None
            }
        }

        fn dsts_16(&self, dev_id: u32, param: u32) -> Option<[u8; 16]> {
            let mut buf = [0u8; 16];
            buf[0..4].copy_from_slice(&METHOD_DSTS.to_le_bytes());
            buf[4..8].copy_from_slice(&8u32.to_le_bytes());
            buf[8..12].copy_from_slice(&dev_id.to_le_bytes());
            buf[12..16].copy_from_slice(&param.to_le_bytes());
            self.ioctl(&buf)
        }

        fn dsts_u32(&self, dev_id: u32, param: u32) -> Option<u32> {
            let out = self.dsts_16(dev_id, param)?;
            Some(u32::from_le_bytes([out[0], out[1], out[2], out[3]]))
        }

        fn devs_bytes(&self, dev_id: u32, payload: &[u8]) -> bool {
            let mut buf = Vec::with_capacity(12 + payload.len());
            buf.extend_from_slice(&METHOD_DEVS.to_le_bytes());
            buf.extend_from_slice(&((4 + payload.len()) as u32).to_le_bytes());
            buf.extend_from_slice(&dev_id.to_le_bytes());
            buf.extend_from_slice(payload);
            self.ioctl(&buf).is_some()
        }

        fn devs_u32(&self, dev_id: u32, val: u32) -> bool {
            self.devs_bytes(dev_id, &val.to_le_bytes())
        }

        pub fn read_rpms(&self) -> (u32, u32) {
            if !self.supported {
                return (0, 0);
            }
            let parse_rpm = |raw: Option<u32>| -> u32 {
                let v = match raw {
                    Some(x) => x,
                    None => return 0,
                };
                if v == 0 || v == 0xFFFF_FFFF {
                    return 0;
                }
                let units = v & 0xFFFF;
                if units > 150 {
                    // Some models return raw RPM directly
                    units
                } else {
                    units * 100
                }
            };
            let cpu = parse_rpm(self.dsts_u32(DEV_CPU_FAN_RPM, 0));
            let gpu = parse_rpm(self.dsts_u32(DEV_GPU_FAN_RPM, 0));
            (cpu, gpu)
        }

        pub fn apply_curves(&self, cpu_manual: Option<u8>, gpu_manual: Option<u8>) -> bool {
            if !self.supported {
                return false;
            }
            let cpu_curve = match cpu_manual {
                Some(pct) => build_safe_ec_curve(pct, false),
                None => self.factory_cpu_curve,
            };
            let gpu_curve = match gpu_manual {
                Some(pct) => build_safe_ec_curve(pct, true),
                None => self.factory_gpu_curve,
            };
            let ok1 = self.devs_bytes(DEV_CPU_FAN_CURVE, &cpu_curve);
            let ok2 = self.devs_bytes(DEV_GPU_FAN_CURVE, &gpu_curve);
            ok1 || ok2
        }

        pub fn restore_full_auto(&self) -> bool {
            if !self.supported {
                return false;
            }
            let ok1 = self.devs_bytes(DEV_CPU_FAN_CURVE, &self.factory_cpu_curve);
            let ok2 = self.devs_bytes(DEV_GPU_FAN_CURVE, &self.factory_gpu_curve);
            // Re-assert thermal mode to release EC custom fan curve lock back to BIOS auto
            let mode = if self.initial_perf_mode <= 2 {
                self.initial_perf_mode
            } else {
                0
            };
            let ok3 = self.devs_u32(DEV_PERF_MODE, mode);
            ok1 || ok2 || ok3
        }
    }

    impl Drop for HardwareFanBackend {
        fn drop(&mut self) {
            if !self.handle.is_null() && self.handle as isize != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.handle);
                }
                self.handle = std::ptr::null_mut();
            }
        }
    }
}

// =========================================================================
// Linux sysfs / hwmon Backend (asus-nb-wmi / asus-ec-sensors / generic pwm)
// =========================================================================

#[cfg(not(target_os = "windows"))]
mod platform {
    use std::fs;
    use std::path::PathBuf;

    pub struct HardwareFanBackend {
        pub name: String,
        pub supported: bool,
        cpu_fan_input: Option<PathBuf>,
        gpu_fan_input: Option<PathBuf>,
        cpu_pwm: Option<PathBuf>,
        cpu_pwm_enable: Option<PathBuf>,
        gpu_pwm: Option<PathBuf>,
        gpu_pwm_enable: Option<PathBuf>,
    }

    impl HardwareFanBackend {
        pub fn open() -> Self {
            let mut me = Self {
                name: "Linux hwmon (None)".to_string(),
                supported: false,
                cpu_fan_input: None,
                gpu_fan_input: None,
                cpu_pwm: None,
                cpu_pwm_enable: None,
                gpu_pwm: None,
                gpu_pwm_enable: None,
            };

            if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
                for entry in entries.flatten() {
                    let dir = entry.path();
                    let name = fs::read_to_string(dir.join("name"))
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    let lower = name.to_lowercase();
                    let is_preferred = lower.contains("asus")
                        || lower.contains("nct")
                        || lower.contains("it87")
                        || lower.contains("dell")
                        || lower.contains("thinkpad");
                    let fan1 = dir.join("fan1_input");
                    if fan1.exists() && (is_preferred || me.cpu_fan_input.is_none()) {
                        me.name = format!("Linux hwmon ({})", name);
                        me.cpu_fan_input = Some(fan1);
                        let fan2 = dir.join("fan2_input");
                        if fan2.exists() {
                            me.gpu_fan_input = Some(fan2);
                        }
                        let pwm1 = dir.join("pwm1");
                        let pwm1_en = dir.join("pwm1_enable");
                        if pwm1.exists() && pwm1_en.exists() {
                            me.cpu_pwm = Some(pwm1);
                            me.cpu_pwm_enable = Some(pwm1_en);
                            me.supported = true;
                        }
                        let pwm2 = dir.join("pwm2");
                        let pwm2_en = dir.join("pwm2_enable");
                        if pwm2.exists() && pwm2_en.exists() {
                            me.gpu_pwm = Some(pwm2);
                            me.gpu_pwm_enable = Some(pwm2_en);
                            me.supported = true;
                        }
                        if is_preferred {
                            break;
                        }
                    }
                }
            }
            me
        }

        pub fn read_rpms(&self) -> (u32, u32) {
            let read_u32 = |p: &Option<PathBuf>| -> u32 {
                p.as_ref()
                    .and_then(|path| fs::read_to_string(path).ok())
                    .and_then(|s| s.trim().parse::<u32>().ok())
                    .unwrap_or(0)
            };
            (read_u32(&self.cpu_fan_input), read_u32(&self.gpu_fan_input))
        }

        pub fn apply_curves(&self, cpu_manual: Option<u8>, gpu_manual: Option<u8>) -> bool {
            let mut ok = false;
            if let (Some(pwm), Some(en)) = (&self.cpu_pwm, &self.cpu_pwm_enable) {
                match cpu_manual {
                    Some(pct) => {
                        let val = ((pct as u32 * 255) / 100).min(255);
                        ok |= fs::write(en, "1").is_ok() && fs::write(pwm, val.to_string()).is_ok();
                    }
                    None => {
                        ok |= fs::write(en, "2").is_ok();
                    }
                }
            }
            if let (Some(pwm), Some(en)) = (&self.gpu_pwm, &self.gpu_pwm_enable) {
                match gpu_manual {
                    Some(pct) => {
                        let val = ((pct as u32 * 255) / 100).min(255);
                        ok |= fs::write(en, "1").is_ok() && fs::write(pwm, val.to_string()).is_ok();
                    }
                    None => {
                        ok |= fs::write(en, "2").is_ok();
                    }
                }
            }
            ok
        }

        pub fn restore_full_auto(&self) -> bool {
            self.apply_curves(None, None)
        }
    }
}

fn worker_loop(
    desired: Arc<Mutex<FanControlDesired>>,
    telemetry: Arc<Mutex<FanTelemetry>>,
    dirty: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    let backend = platform::HardwareFanBackend::open();
    {
        let mut t = telemetry.lock().unwrap();
        t.backend_name = backend.name.clone();
        t.supported = backend.supported;
        t.last_status = if backend.supported {
            "System Auto".to_string()
        } else {
            "No Fan EC Detected".to_string()
        };
    }

    let mut was_manual_active = false;
    let mut last_applied_cpu: Option<u8> = None;
    let mut last_applied_gpu: Option<u8> = None;
    let mut last_rpm_poll = Instant::now() - Duration::from_secs(5);
    let mut last_curve_refresh = Instant::now() - Duration::from_secs(10);

    loop {
        if stop.load(Ordering::Acquire) {
            if was_manual_active && backend.supported {
                let _ = backend.restore_full_auto();
            }
            break;
        }

        let snap = desired.lock().unwrap().clone();
        let (eff_cpu, safe_cpu, clamp_cpu) =
            effective_fan_pct(snap.cpu_manual_pct, snap.cpu_temp_c, false);
        let (eff_gpu, safe_gpu, clamp_gpu) =
            effective_fan_pct(snap.gpu_manual_pct, snap.gpu_temp_c, true);

        let target_cpu = if snap.cpu_auto { None } else { Some(eff_cpu) };
        let target_gpu = if snap.gpu_auto { None } else { Some(eff_gpu) };

        let is_dirty = dirty.swap(false, Ordering::AcqRel);
        let targets_changed = target_cpu != last_applied_cpu || target_gpu != last_applied_gpu;
        let manual_now = target_cpu.is_some() || target_gpu.is_some();
        let heartbeat_due = manual_now && last_curve_refresh.elapsed() >= Duration::from_secs(4);

        let mut status_update: Option<String> = None;

        if backend.supported && (is_dirty || targets_changed || heartbeat_due) {
            if !manual_now {
                if was_manual_active {
                    let ok = backend.restore_full_auto();
                    was_manual_active = false;
                    last_applied_cpu = None;
                    last_applied_gpu = None;
                    last_curve_refresh = Instant::now();
                    status_update = Some(if ok {
                        "System Auto Restored".to_string()
                    } else {
                        "Auto Restore Failed".to_string()
                    });
                }
            } else {
                let ok = backend.apply_curves(target_cpu, target_gpu);
                was_manual_active = true;
                last_applied_cpu = target_cpu;
                last_applied_gpu = target_gpu;
                last_curve_refresh = Instant::now();
                status_update = Some(if ok {
                    if clamp_cpu || clamp_gpu {
                        "Manual + Safety Floor Active".to_string()
                    } else {
                        "Manual Override Active".to_string()
                    }
                } else {
                    "EC Write Rejected (Try Admin)".to_string()
                });
            }
        }

        // Poll live fan RPMs once per second
        let mut polled_rpms = None;
        if last_rpm_poll.elapsed() >= Duration::from_millis(900) {
            last_rpm_poll = Instant::now();
            polled_rpms = Some(backend.read_rpms());
        }

        {
            let mut t = telemetry.lock().unwrap();
            if let Some((c_rpm, g_rpm)) = polled_rpms {
                t.cpu_rpm = c_rpm;
                t.gpu_rpm = g_rpm;
            }
            t.cpu_effective_pct = eff_cpu;
            t.gpu_effective_pct = eff_gpu;
            t.cpu_safe_min_pct = safe_cpu;
            t.gpu_safe_min_pct = safe_gpu;
            t.cpu_safety_clamped = !snap.cpu_auto && clamp_cpu;
            t.gpu_safety_clamped = !snap.gpu_auto && clamp_gpu;
            if let Some(st) = status_update {
                t.last_status = st;
            }
        }

        thread::sleep(Duration::from_millis(65));
    }
}
