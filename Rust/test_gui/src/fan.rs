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
    pub cpu_supported: bool,
    pub gpu_supported: bool,
    pub cpu_rpm: u32,
    pub gpu_rpm: u32,
    pub cpu_pct_readback: Option<u8>,
    pub gpu_pct_readback: Option<u8>,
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
            cpu_supported: false,
            gpu_supported: false,
            cpu_rpm: 0,
            gpu_rpm: 0,
            cpu_pct_readback: None,
            gpu_pct_readback: None,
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

#[derive(Clone, Copy, Debug, Default)]
struct FanReading {
    cpu_rpm: u32,
    gpu_rpm: u32,
    cpu_pct: Option<u8>,
    gpu_pct: Option<u8>,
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
/// Slightly stricter than CPU because GPUs typically throttle around ~84-87°C.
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
        // Best-effort restore to Auto on exit if manual mode was active
        let mut d = self.desired.lock().unwrap();
        if !d.cpu_auto || !d.gpu_auto {
            d.cpu_auto = true;
            d.gpu_auto = true;
            self.dirty.store(true, Ordering::Release);
        }
    }
}

// =========================================================================
// Windows Multi-Tier Hardware Fan Backend:
//   Tier 1: Native ASUS ATKACPI Kernel Driver (ROG / TUF / Zenbook / VivoBook)
//   Tier 2: Native NVIDIA NVML (nvml.dll — any desktop NVIDIA GPU)
//   Tier 3: LibreHardwareMonitor / OpenHardwareMonitor WMI RPM telemetry bridge
// =========================================================================

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const OPEN_EXISTING: u32 = 3;
    const INVALID_HANDLE_VALUE: isize = -1;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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
        fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
        fn FreeLibrary(h_lib_module: *mut c_void) -> i32;
    }

    // --- Tier 1: ASUS ATKACPI ---
    struct AsusAtkBackend {
        handle: *mut c_void,
        factory_cpu_curve: [u8; 16],
        factory_gpu_curve: [u8; 16],
        initial_perf_mode: u32,
    }

    impl AsusAtkBackend {
        fn open() -> Option<Self> {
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
                return None;
            }
            let mut me = Self {
                handle,
                factory_cpu_curve: default_factory_curve(false),
                factory_gpu_curve: default_factory_curve(true),
                initial_perf_mode: 0,
            };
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
            Some(me)
        }

        fn ioctl(&self, in_buf: &[u8]) -> Option<[u8; 16]> {
            if self.handle.is_null() {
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

        fn read_rpms(&self) -> (u32, u32) {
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
                    units
                } else {
                    units * 100
                }
            };
            (
                parse_rpm(self.dsts_u32(DEV_CPU_FAN_RPM, 0)),
                parse_rpm(self.dsts_u32(DEV_GPU_FAN_RPM, 0)),
            )
        }

        fn apply_curves(&self, cpu_manual: Option<u8>, gpu_manual: Option<u8>) -> bool {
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

        fn restore_full_auto(&self) -> bool {
            let ok1 = self.devs_bytes(DEV_CPU_FAN_CURVE, &self.factory_cpu_curve);
            let ok2 = self.devs_bytes(DEV_GPU_FAN_CURVE, &self.factory_gpu_curve);
            let mode = if self.initial_perf_mode <= 2 {
                self.initial_perf_mode
            } else {
                0
            };
            let ok3 = self.devs_u32(DEV_PERF_MODE, mode);
            ok1 || ok2 || ok3
        }
    }

    impl Drop for AsusAtkBackend {
        fn drop(&mut self) {
            if !self.handle.is_null() && self.handle as isize != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.handle);
                }
                self.handle = std::ptr::null_mut();
            }
        }
    }

    // --- Tier 2: Dynamic NVIDIA NVML (Any Desktop NVIDIA GPU on Windows) ---
    type NvmlInitFn = unsafe extern "C" fn() -> i32;
    type NvmlShutdownFn = unsafe extern "C" fn() -> i32;
    type NvmlGetHandleFn = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
    type NvmlGetFanSpeedFn = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
    type NvmlGetNumFansFn = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
    type NvmlSetFanSpeedFn = unsafe extern "C" fn(*mut c_void, u32, u32) -> i32;
    type NvmlSetDefaultFanFn = unsafe extern "C" fn(*mut c_void, u32) -> i32;

    struct NvmlGpuBackend {
        lib: *mut c_void,
        dev: *mut c_void,
        num_fans: u32,
        shutdown: Option<NvmlShutdownFn>,
        get_fan_speed: NvmlGetFanSpeedFn,
        set_fan_speed: Option<NvmlSetFanSpeedFn>,
        set_default_fan: Option<NvmlSetDefaultFanFn>,
    }

    impl NvmlGpuBackend {
        fn open() -> Option<Self> {
            let mut candidates: Vec<String> = vec!["nvml.dll".to_string()];
            if let Ok(pf) = std::env::var("ProgramFiles") {
                candidates.push(format!("{}\\NVIDIA Corporation\\NVSMI\\nvml.dll", pf));
            }
            let mut lib = std::ptr::null_mut();
            for cand in candidates {
                let wide: Vec<u16> = format!("{}\0", cand).encode_utf16().collect();
                let h = unsafe { LoadLibraryW(wide.as_ptr()) };
                if !h.is_null() {
                    lib = h;
                    break;
                }
            }
            if lib.is_null() {
                return None;
            }

            unsafe {
                let sym = |name: &str| -> *mut c_void {
                    let cstr = format!("{}\0", name);
                    GetProcAddress(lib, cstr.as_ptr())
                };

                let init_ptr = sym("nvmlInit_v2");
                let handle_ptr = sym("nvmlDeviceGetHandleByIndex_v2");
                let get_spd_ptr = sym("nvmlDeviceGetFanSpeed");
                if init_ptr.is_null() || handle_ptr.is_null() || get_spd_ptr.is_null() {
                    FreeLibrary(lib);
                    return None;
                }

                let init: NvmlInitFn = std::mem::transmute(init_ptr);
                let get_handle: NvmlGetHandleFn = std::mem::transmute(handle_ptr);
                let get_fan_speed: NvmlGetFanSpeedFn = std::mem::transmute(get_spd_ptr);
                let shutdown_ptr = sym("nvmlShutdown");
                let shutdown: Option<NvmlShutdownFn> = if shutdown_ptr.is_null() {
                    None
                } else {
                    Some(std::mem::transmute(shutdown_ptr))
                };

                if init() != 0 {
                    FreeLibrary(lib);
                    return None;
                }

                let mut dev = std::ptr::null_mut();
                if get_handle(0, &mut dev) != 0 || dev.is_null() {
                    if let Some(sd) = shutdown {
                        sd();
                    }
                    FreeLibrary(lib);
                    return None;
                }

                // Verify the GPU actually reports a real fan speed (skips Optimus laptop GPUs controlled by EC)
                let mut test_speed: u32 = 0;
                if get_fan_speed(dev, &mut test_speed) != 0 {
                    if let Some(sd) = shutdown {
                        sd();
                    }
                    FreeLibrary(lib);
                    return None;
                }

                let num_fans_ptr = sym("nvmlDeviceGetNumFans");
                let mut num_fans = 1u32;
                if !num_fans_ptr.is_null() {
                    let get_num: NvmlGetNumFansFn = std::mem::transmute(num_fans_ptr);
                    let mut n = 0u32;
                    if get_num(dev, &mut n) == 0 && n > 0 {
                        num_fans = n.min(4);
                    }
                }

                let set_ptr = sym("nvmlDeviceSetFanSpeed_v2");
                let def_ptr = sym("nvmlDeviceSetDefaultFanSpeed_v2");
                let set_fan_speed: Option<NvmlSetFanSpeedFn> = if set_ptr.is_null() {
                    None
                } else {
                    Some(std::mem::transmute(set_ptr))
                };
                let set_default_fan: Option<NvmlSetDefaultFanFn> = if def_ptr.is_null() {
                    None
                } else {
                    Some(std::mem::transmute(def_ptr))
                };

                Some(Self {
                    lib,
                    dev,
                    num_fans,
                    shutdown,
                    get_fan_speed,
                    set_fan_speed,
                    set_default_fan,
                })
            }
        }

        fn can_control(&self) -> bool {
            self.set_fan_speed.is_some()
        }

        fn read_fan_pct(&self) -> Option<u8> {
            let mut spd: u32 = 0;
            let rc = unsafe { (self.get_fan_speed)(self.dev, &mut spd) };
            if rc == 0 {
                Some(spd.min(100) as u8)
            } else {
                None
            }
        }

        fn set_manual(&self, pct: u8) -> bool {
            let Some(f) = self.set_fan_speed else {
                return false;
            };
            let mut ok = false;
            for idx in 0..self.num_fans {
                if unsafe { f(self.dev, idx, pct.min(100) as u32) } == 0 {
                    ok = true;
                }
            }
            ok
        }

        fn restore_auto(&self) -> bool {
            let Some(f) = self.set_default_fan else {
                return false;
            };
            let mut ok = false;
            for idx in 0..self.num_fans {
                if unsafe { f(self.dev, idx) } == 0 {
                    ok = true;
                }
            }
            ok
        }
    }

    impl Drop for NvmlGpuBackend {
        fn drop(&mut self) {
            if let Some(sd) = self.shutdown {
                unsafe {
                    sd();
                }
            }
            if !self.lib.is_null() {
                unsafe {
                    FreeLibrary(self.lib);
                }
                self.lib = std::ptr::null_mut();
            }
        }
    }

    // --- Tier 3: Optional LibreHardwareMonitor / OpenHardwareMonitor WMI RPM Bridge ---
    struct WmiFanBridge {
        namespace: String,
        last_poll: Instant,
        cached_cpu_rpm: u32,
        cached_gpu_rpm: u32,
    }

    impl WmiFanBridge {
        fn detect() -> Option<Self> {
            let script = "foreach ($ns in @('root\\LibreHardwareMonitor','root\\OpenHardwareMonitor')) { try { $s = Get-CimInstance -Namespace $ns -ClassName Sensor -Filter \"SensorType='Fan'\" -ErrorAction Stop | Select-Object -First 1; if ($s) { Write-Output $ns; break } } catch {} }";
            let out = Command::new("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .ok()?;
            let ns = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if ns.is_empty() {
                None
            } else {
                Some(Self {
                    namespace: ns,
                    last_poll: Instant::now() - Duration::from_secs(10),
                    cached_cpu_rpm: 0,
                    cached_gpu_rpm: 0,
                })
            }
        }

        fn poll_rpms(&mut self) -> (u32, u32) {
            if self.last_poll.elapsed() < Duration::from_secs(2) {
                return (self.cached_cpu_rpm, self.cached_gpu_rpm);
            }
            self.last_poll = Instant::now();
            let script = format!(
                "Get-CimInstance -Namespace '{}' -ClassName Sensor -Filter \"SensorType='Fan'\" -ErrorAction SilentlyContinue | ForEach-Object {{ \"$($_.Name)|$($_.Value)\" }}",
                self.namespace
            );
            if let Ok(out) = Command::new("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                let text = String::from_utf8_lossy(&out.stdout);
                let mut cpu = 0u32;
                let mut gpu = 0u32;
                let mut first_rpm = 0u32;
                for line in text.lines() {
                    let mut parts = line.split('|');
                    let name = parts.next().unwrap_or("").trim().to_lowercase();
                    let val = parts
                        .next()
                        .and_then(|v| v.trim().parse::<f32>().ok())
                        .unwrap_or(0.0)
                        .round() as u32;
                    if val == 0 {
                        continue;
                    }
                    if first_rpm == 0 {
                        first_rpm = val;
                    }
                    if name.contains("gpu") || name.contains("vga") {
                        if gpu == 0 {
                            gpu = val;
                        }
                    } else if name.contains("cpu") || name.contains("fan #1") || name.contains("fan 1") {
                        if cpu == 0 {
                            cpu = val;
                        }
                    }
                }
                if cpu == 0 && first_rpm > 0 {
                    cpu = first_rpm;
                }
                self.cached_cpu_rpm = cpu;
                self.cached_gpu_rpm = gpu;
            }
            (self.cached_cpu_rpm, self.cached_gpu_rpm)
        }
    }

    pub struct HardwareFanBackend {
        pub name: String,
        pub cpu_supported: bool,
        pub gpu_supported: bool,
        asus: Option<AsusAtkBackend>,
        nvml: Option<NvmlGpuBackend>,
        wmi_bridge: Option<WmiFanBridge>,
    }

    impl HardwareFanBackend {
        pub fn open() -> Self {
            // Tier 1: Native ASUS ATKACPI (full CPU + GPU EC curve control & RPM)
            if let Some(asus) = AsusAtkBackend::open() {
                return Self {
                    name: "ASUS ROG ATKACPI".to_string(),
                    cpu_supported: true,
                    gpu_supported: true,
                    asus: Some(asus),
                    nvml: None,
                    wmi_bridge: None,
                };
            }

            // Tier 2 + 3 for non-ASUS Windows desktops & laptops
            let nvml = NvmlGpuBackend::open();
            let wmi_bridge = WmiFanBridge::detect();
            let gpu_ctrl = nvml.as_ref().map(|n| n.can_control()).unwrap_or(false);

            let name = match (&nvml, &wmi_bridge) {
                (Some(_), Some(_)) => "NVIDIA NVML + LHM".to_string(),
                (Some(_), None) => "NVIDIA NVML".to_string(),
                (None, Some(_)) => "LHM WMI (Read-Only)".to_string(),
                (None, None) => "No EC Interface".to_string(),
            };

            Self {
                name,
                cpu_supported: false,
                gpu_supported: gpu_ctrl,
                asus: None,
                nvml,
                wmi_bridge,
            }
        }

        pub fn read_status(&mut self) -> FanReading {
            if let Some(asus) = &self.asus {
                let (cpu_rpm, gpu_rpm) = asus.read_rpms();
                return FanReading {
                    cpu_rpm,
                    gpu_rpm,
                    cpu_pct: None,
                    gpu_pct: None,
                };
            }
            let mut reading = FanReading::default();
            if let Some(wmi) = &mut self.wmi_bridge {
                let (c, g) = wmi.poll_rpms();
                reading.cpu_rpm = c;
                reading.gpu_rpm = g;
            }
            if let Some(nvml) = &self.nvml {
                reading.gpu_pct = nvml.read_fan_pct();
            }
            reading
        }

        pub fn apply_curves(&self, cpu_manual: Option<u8>, gpu_manual: Option<u8>) -> bool {
            if let Some(asus) = &self.asus {
                return asus.apply_curves(cpu_manual, gpu_manual);
            }
            if let Some(nvml) = &self.nvml {
                return match gpu_manual {
                    Some(pct) => nvml.set_manual(pct),
                    None => nvml.restore_auto(),
                };
            }
            false
        }

        pub fn restore_full_auto(&self) -> bool {
            if let Some(asus) = &self.asus {
                return asus.restore_full_auto();
            }
            if let Some(nvml) = &self.nvml {
                return nvml.restore_auto();
            }
            false
        }
    }
}

// =========================================================================
// Linux Multi-hwmon + Dynamic NVIDIA NVML (libnvidia-ml.so.1) Backend
// =========================================================================

#[cfg(not(target_os = "windows"))]
mod platform {
    use super::*;
    use std::ffi::{c_int, c_void};
    use std::fs::{self, OpenOptions};
    use std::path::{Path, PathBuf};

    const RTLD_LAZY: c_int = 1;

    #[link(name = "dl")]
    unsafe extern "C" {
        fn dlopen(filename: *const u8, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const u8) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    type NvmlInitFn = unsafe extern "C" fn() -> i32;
    type NvmlShutdownFn = unsafe extern "C" fn() -> i32;
    type NvmlGetHandleFn = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
    type NvmlGetFanSpeedFn = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
    type NvmlGetNumFansFn = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
    type NvmlSetFanSpeedFn = unsafe extern "C" fn(*mut c_void, u32, u32) -> i32;
    type NvmlSetDefaultFanFn = unsafe extern "C" fn(*mut c_void, u32) -> i32;

    struct LinuxNvmlBackend {
        lib: *mut c_void,
        dev: *mut c_void,
        num_fans: u32,
        shutdown: Option<NvmlShutdownFn>,
        get_fan_speed: NvmlGetFanSpeedFn,
        set_fan_speed: Option<NvmlSetFanSpeedFn>,
        set_default_fan: Option<NvmlSetDefaultFanFn>,
    }

    impl LinuxNvmlBackend {
        fn open() -> Option<Self> {
            let mut lib = std::ptr::null_mut();
            for cand in ["libnvidia-ml.so.1\0", "libnvidia-ml.so\0"] {
                let h = unsafe { dlopen(cand.as_ptr(), RTLD_LAZY) };
                if !h.is_null() {
                    lib = h;
                    break;
                }
            }
            if lib.is_null() {
                return None;
            }
            unsafe {
                let sym = |name: &str| -> *mut c_void {
                    let cstr = format!("{}\0", name);
                    dlsym(lib, cstr.as_ptr())
                };
                let init_ptr = sym("nvmlInit_v2");
                let handle_ptr = sym("nvmlDeviceGetHandleByIndex_v2");
                let get_spd_ptr = sym("nvmlDeviceGetFanSpeed");
                if init_ptr.is_null() || handle_ptr.is_null() || get_spd_ptr.is_null() {
                    dlclose(lib);
                    return None;
                }
                let init: NvmlInitFn = std::mem::transmute(init_ptr);
                let get_handle: NvmlGetHandleFn = std::mem::transmute(handle_ptr);
                let get_fan_speed: NvmlGetFanSpeedFn = std::mem::transmute(get_spd_ptr);
                let shutdown_ptr = sym("nvmlShutdown");
                let shutdown: Option<NvmlShutdownFn> = if shutdown_ptr.is_null() {
                    None
                } else {
                    Some(std::mem::transmute(shutdown_ptr))
                };
                if init() != 0 {
                    dlclose(lib);
                    return None;
                }
                let mut dev = std::ptr::null_mut();
                if get_handle(0, &mut dev) != 0 || dev.is_null() {
                    if let Some(sd) = shutdown {
                        sd();
                    }
                    dlclose(lib);
                    return None;
                }
                let mut test_spd: u32 = 0;
                if get_fan_speed(dev, &mut test_spd) != 0 {
                    if let Some(sd) = shutdown {
                        sd();
                    }
                    dlclose(lib);
                    return None;
                }
                let num_fans_ptr = sym("nvmlDeviceGetNumFans");
                let mut num_fans = 1u32;
                if !num_fans_ptr.is_null() {
                    let get_num: NvmlGetNumFansFn = std::mem::transmute(num_fans_ptr);
                    let mut n = 0u32;
                    if get_num(dev, &mut n) == 0 && n > 0 {
                        num_fans = n.min(4);
                    }
                }
                let set_ptr = sym("nvmlDeviceSetFanSpeed_v2");
                let def_ptr = sym("nvmlDeviceSetDefaultFanSpeed_v2");
                Some(Self {
                    lib,
                    dev,
                    num_fans,
                    shutdown,
                    get_fan_speed,
                    set_fan_speed: if set_ptr.is_null() {
                        None
                    } else {
                        Some(std::mem::transmute(set_ptr))
                    },
                    set_default_fan: if def_ptr.is_null() {
                        None
                    } else {
                        Some(std::mem::transmute(def_ptr))
                    },
                })
            }
        }

        fn can_control(&self) -> bool {
            self.set_fan_speed.is_some()
        }

        fn read_fan_pct(&self) -> Option<u8> {
            let mut spd: u32 = 0;
            if unsafe { (self.get_fan_speed)(self.dev, &mut spd) } == 0 {
                Some(spd.min(100) as u8)
            } else {
                None
            }
        }

        fn set_manual(&self, pct: u8) -> bool {
            let Some(f) = self.set_fan_speed else {
                return false;
            };
            let mut ok = false;
            for idx in 0..self.num_fans {
                if unsafe { f(self.dev, idx, pct.min(100) as u32) } == 0 {
                    ok = true;
                }
            }
            ok
        }

        fn restore_auto(&self) -> bool {
            let Some(f) = self.set_default_fan else {
                return false;
            };
            let mut ok = false;
            for idx in 0..self.num_fans {
                if unsafe { f(self.dev, idx) } == 0 {
                    ok = true;
                }
            }
            ok
        }
    }

    impl Drop for LinuxNvmlBackend {
        fn drop(&mut self) {
            if let Some(sd) = self.shutdown {
                unsafe {
                    sd();
                }
            }
            if !self.lib.is_null() {
                unsafe {
                    dlclose(self.lib);
                }
                self.lib = std::ptr::null_mut();
            }
        }
    }

    #[derive(Clone, Debug)]
    enum LinuxFanControl {
        /// Standard Linux hwmon PWM (`pwmX` 0..max + `pwmX_enable`: 1=manual, 2=auto)
        DirectPwm {
            pwm: PathBuf,
            pwm_enable: PathBuf,
            pwm_max: u32,
            chip_name: String,
        },
        /// ASUS Linux `asus_custom_fan_curve` (`pwmX_enable` + `pwmX_auto_point{1..8}_temp/pwm`)
        AsusCurve {
            dir: PathBuf,
            idx: u8,
            pwm_enable: PathBuf,
            chip_name: String,
        },
    }

    impl LinuxFanControl {
        fn chip_name(&self) -> &str {
            match self {
                Self::DirectPwm { chip_name, .. } | Self::AsusCurve { chip_name, .. } => chip_name,
            }
        }
    }

    fn is_writable(p: &Path) -> bool {
        OpenOptions::new().write(true).open(p).is_ok()
    }

    fn detect_asus_curve(dir: &Path, idx: u8, chip: &str) -> Option<LinuxFanControl> {
        let pwm_en = dir.join(format!("pwm{}_enable", idx));
        let pt1_t = dir.join(format!("pwm{}_auto_point1_temp", idx));
        let pt1_p = dir.join(format!("pwm{}_auto_point1_pwm", idx));
        if pwm_en.exists() && pt1_t.exists() && pt1_p.exists() && is_writable(&pwm_en) && is_writable(&pt1_p) {
            Some(LinuxFanControl::AsusCurve {
                dir: dir.to_path_buf(),
                idx,
                pwm_enable: pwm_en,
                chip_name: chip.to_string(),
            })
        } else {
            None
        }
    }

    fn detect_direct_pwm(dir: &Path, idx: u8, chip: &str) -> Option<LinuxFanControl> {
        let pwm = dir.join(format!("pwm{}", idx));
        let pwm_en = dir.join(format!("pwm{}_enable", idx));
        if pwm.exists() && pwm_en.exists() && is_writable(&pwm) && is_writable(&pwm_en) {
            let pwm_max = fs::read_to_string(dir.join(format!("pwm{}_max", idx)))
                .ok()
                .and_then(|s| s.trim().parse::<u32>().ok())
                .filter(|&v| v > 0)
                .unwrap_or(255);
            Some(LinuxFanControl::DirectPwm {
                pwm,
                pwm_enable: pwm_en,
                pwm_max,
                chip_name: chip.to_string(),
            })
        } else {
            None
        }
    }

    pub struct HardwareFanBackend {
        pub name: String,
        pub cpu_supported: bool,
        pub gpu_supported: bool,
        cpu_rpm_input: Option<(PathBuf, String)>,
        gpu_rpm_input: Option<(PathBuf, String)>,
        cpu_ctrl: Option<LinuxFanControl>,
        gpu_ctrl: Option<LinuxFanControl>,
        nvml: Option<LinuxNvmlBackend>,
    }

    impl HardwareFanBackend {
        pub fn open() -> Self {
            let mut cpu_rpm_input: Option<(PathBuf, String)> = None;
            let mut gpu_rpm_input: Option<(PathBuf, String)> = None;
            let mut cpu_rpm_score = 0u8;
            let mut gpu_rpm_score = 0u8;

            let mut cpu_ctrl: Option<LinuxFanControl> = None;
            let mut gpu_ctrl: Option<LinuxFanControl> = None;
            let mut cpu_ctrl_score = 0u8;
            let mut gpu_ctrl_score = 0u8;

            if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
                for entry in entries.flatten() {
                    let dir = entry.path();
                    let chip = fs::read_to_string(dir.join("name"))
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    let lower = chip.to_lowercase();

                    // 1. Dedicated ASUS Linux kernel fan curve hwmon (`asus_custom_fan_curve`)
                    if lower.contains("asus_custom_fan_curve") {
                        if let Some(c) = detect_asus_curve(&dir, 1, &chip) {
                            if 12 > cpu_ctrl_score {
                                cpu_ctrl_score = 12;
                                cpu_ctrl = Some(c);
                            }
                        }
                        if let Some(g) = detect_asus_curve(&dir, 2, &chip) {
                            if 12 > gpu_ctrl_score {
                                gpu_ctrl_score = 12;
                                gpu_ctrl = Some(g);
                            }
                        }
                        continue;
                    }

                    let is_gpu_chip = lower.contains("amdgpu")
                        || lower.contains("nouveau")
                        || lower.contains("radeon")
                        || lower.contains("xe");
                    let is_laptop_ec = lower.contains("asus")
                        || lower.contains("thinkpad")
                        || lower.contains("dell_smm")
                        || lower.contains("hp")
                        || lower.contains("msi")
                        || lower.contains("acer");
                    let is_superio = lower.contains("nct")
                        || lower.contains("it87")
                        || lower.contains("it86")
                        || lower.contains("f718")
                        || lower.contains("corsair")
                        || lower.contains("aquacomputer");

                    // 2. Discrete GPU hwmon (AMD / Nouveau / Intel)
                    if is_gpu_chip {
                        let fan1 = dir.join("fan1_input");
                        if fan1.exists() && 10 > gpu_rpm_score {
                            gpu_rpm_score = 10;
                            gpu_rpm_input = Some((fan1, chip.clone()));
                        }
                        if let Some(ctrl) = detect_direct_pwm(&dir, 1, &chip) {
                            if 10 > gpu_ctrl_score {
                                gpu_ctrl_score = 10;
                                gpu_ctrl = Some(ctrl);
                            }
                        }
                        continue;
                    }

                    // 3. Laptop EC / Motherboard Super I/O channels (fan1..fan6, pwm1..pwm6)
                    let base = if is_laptop_ec {
                        9
                    } else if is_superio {
                        7
                    } else {
                        3
                    };

                    for idx in 1..=6u8 {
                        let label = fs::read_to_string(dir.join(format!("fan{}_label", idx)))
                            .unwrap_or_default()
                            .trim()
                            .to_lowercase();
                        let is_gpu_slot =
                            label.contains("gpu") || (is_laptop_ec && idx == 2 && label.is_empty());
                        let is_cpu_slot =
                            label.contains("cpu") || (idx == 1 && !label.contains("gpu"));

                        let fan_in = dir.join(format!("fan{}_input", idx));
                        if fan_in.exists() {
                            if is_gpu_slot {
                                let sc = base + if label.contains("gpu") { 2 } else { 0 };
                                if sc > gpu_rpm_score {
                                    gpu_rpm_score = sc;
                                    gpu_rpm_input = Some((fan_in, chip.clone()));
                                }
                            } else if is_cpu_slot {
                                let sc = base + if label.contains("cpu") { 2 } else { 0 };
                                if sc > cpu_rpm_score {
                                    cpu_rpm_score = sc;
                                    cpu_rpm_input = Some((fan_in, chip.clone()));
                                }
                            }
                        }

                        if let Some(ctrl) = detect_asus_curve(&dir, idx, &chip)
                            .or_else(|| detect_direct_pwm(&dir, idx, &chip))
                        {
                            if is_gpu_slot {
                                let sc = base + if label.contains("gpu") { 2 } else { 0 };
                                if sc > gpu_ctrl_score {
                                    gpu_ctrl_score = sc;
                                    gpu_ctrl = Some(ctrl);
                                }
                            } else if is_cpu_slot {
                                let sc = base + if label.contains("cpu") { 2 } else { 0 };
                                if sc > cpu_ctrl_score {
                                    cpu_ctrl_score = sc;
                                    cpu_ctrl = Some(ctrl);
                                }
                            }
                        }
                    }
                }
            }

            // If no writable GPU hwmon found (e.g. proprietary NVIDIA driver), load libnvidia-ml.so.1
            let nvml = if gpu_ctrl.is_some() {
                None
            } else {
                LinuxNvmlBackend::open()
            };

            let cpu_supported = cpu_ctrl.is_some();
            let gpu_supported = gpu_ctrl.is_some()
                || nvml.as_ref().map(|n| n.can_control()).unwrap_or(false);

            let mut parts: Vec<String> = Vec::new();
            let mut push_unique = |s: &str| {
                if !s.is_empty() && !parts.iter().any(|p| p == s) {
                    parts.push(s.to_string());
                }
            };
            if let Some(c) = &cpu_ctrl {
                push_unique(c.chip_name());
            } else if let Some((_, c)) = &cpu_rpm_input {
                push_unique(c);
            }
            if let Some(g) = &gpu_ctrl {
                push_unique(g.chip_name());
            } else if let Some((_, g)) = &gpu_rpm_input {
                push_unique(g);
            }
            if nvml.is_some() {
                push_unique("NVML");
            }
            let name = if parts.is_empty() {
                "Linux hwmon (None)".to_string()
            } else {
                format!("hwmon ({})", parts.join(" + "))
            };

            Self {
                name,
                cpu_supported,
                gpu_supported,
                cpu_rpm_input,
                gpu_rpm_input,
                cpu_ctrl,
                gpu_ctrl,
                nvml,
            }
        }

        pub fn read_status(&mut self) -> FanReading {
            let read_rpm = |inp: &Option<(PathBuf, String)>| -> u32 {
                inp.as_ref()
                    .and_then(|(p, _)| fs::read_to_string(p).ok())
                    .and_then(|s| s.trim().parse::<u32>().ok())
                    .unwrap_or(0)
            };
            let read_ctrl_pct = |ctrl: &Option<LinuxFanControl>| -> Option<u8> {
                match ctrl.as_ref()? {
                    LinuxFanControl::DirectPwm { pwm, pwm_max, .. } => {
                        let raw = fs::read_to_string(pwm)
                            .ok()
                            .and_then(|s| s.trim().parse::<u32>().ok())?;
                        Some(((raw * 100) / (*pwm_max).max(1)).min(100) as u8)
                    }
                    LinuxFanControl::AsusCurve { .. } => None,
                }
            };

            let gpu_pct = self
                .nvml
                .as_ref()
                .and_then(|n| n.read_fan_pct())
                .or_else(|| read_ctrl_pct(&self.gpu_ctrl));

            FanReading {
                cpu_rpm: read_rpm(&self.cpu_rpm_input),
                gpu_rpm: read_rpm(&self.gpu_rpm_input),
                cpu_pct: read_ctrl_pct(&self.cpu_ctrl),
                gpu_pct,
            }
        }

        pub fn apply_curves(&self, cpu_manual: Option<u8>, gpu_manual: Option<u8>) -> bool {
            let apply_ctrl = |ctrl: &Option<LinuxFanControl>, manual: Option<u8>, is_gpu: bool| -> bool {
                let Some(c) = ctrl else {
                    return false;
                };
                match c {
                    LinuxFanControl::DirectPwm {
                        pwm,
                        pwm_enable,
                        pwm_max,
                        ..
                    } => match manual {
                        Some(pct) => {
                            let val = ((pct as u32 * *pwm_max) / 100).min(*pwm_max);
                            fs::write(pwm_enable, "1").is_ok()
                                && fs::write(pwm, val.to_string()).is_ok()
                        }
                        None => fs::write(pwm_enable, "2").is_ok(),
                    },
                    LinuxFanControl::AsusCurve {
                        dir,
                        idx,
                        pwm_enable,
                        ..
                    } => match manual {
                        Some(pct) => {
                            // Write full 8-point safety-guarded curve into asus_custom_fan_curve
                            let curve = build_safe_ec_curve(pct, is_gpu);
                            let mut all_ok = true;
                            for pt in 0..8usize {
                                let t_path = dir.join(format!("pwm{}_auto_point{}_temp", idx, pt + 1));
                                let p_path = dir.join(format!("pwm{}_auto_point{}_pwm", idx, pt + 1));
                                let pwm_val = ((curve[8 + pt] as u32 * 255) / 100).min(255);
                                all_ok &= fs::write(&t_path, curve[pt].to_string()).is_ok();
                                all_ok &= fs::write(&p_path, pwm_val.to_string()).is_ok();
                            }
                            all_ok && fs::write(pwm_enable, "1").is_ok()
                        }
                        None => fs::write(pwm_enable, "2").is_ok(),
                    },
                }
            };

            let mut ok = apply_ctrl(&self.cpu_ctrl, cpu_manual, false);
            if self.gpu_ctrl.is_some() {
                ok |= apply_ctrl(&self.gpu_ctrl, gpu_manual, true);
            } else if let Some(nvml) = &self.nvml {
                ok |= match gpu_manual {
                    Some(pct) => nvml.set_manual(pct),
                    None => nvml.restore_auto(),
                };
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
    let mut backend = platform::HardwareFanBackend::open();
    let any_supported = backend.cpu_supported || backend.gpu_supported;
    {
        let mut t = telemetry.lock().unwrap();
        t.backend_name = backend.name.clone();
        t.supported = any_supported;
        t.cpu_supported = backend.cpu_supported;
        t.gpu_supported = backend.gpu_supported;
        t.last_status = if any_supported {
            "System Auto".to_string()
        } else {
            "Read-Only / No Fan EC".to_string()
        };
    }

    let mut was_manual_active = false;
    let mut last_applied_cpu: Option<u8> = None;
    let mut last_applied_gpu: Option<u8> = None;
    let mut last_rpm_poll = Instant::now() - Duration::from_secs(5);
    let mut last_curve_refresh = Instant::now() - Duration::from_secs(10);

    loop {
        if stop.load(Ordering::Acquire) {
            if was_manual_active && any_supported {
                let _ = backend.restore_full_auto();
            }
            break;
        }

        let snap = desired.lock().unwrap().clone();
        let (eff_cpu, safe_cpu, clamp_cpu) =
            effective_fan_pct(snap.cpu_manual_pct, snap.cpu_temp_c, false);
        let (eff_gpu, safe_gpu, clamp_gpu) =
            effective_fan_pct(snap.gpu_manual_pct, snap.gpu_temp_c, true);

        let target_cpu = if snap.cpu_auto || !backend.cpu_supported {
            None
        } else {
            Some(eff_cpu)
        };
        let target_gpu = if snap.gpu_auto || !backend.gpu_supported {
            None
        } else {
            Some(eff_gpu)
        };

        let is_dirty = dirty.swap(false, Ordering::AcqRel);
        let targets_changed = target_cpu != last_applied_cpu || target_gpu != last_applied_gpu;
        let manual_now = target_cpu.is_some() || target_gpu.is_some();
        let heartbeat_due = manual_now && last_curve_refresh.elapsed() >= Duration::from_secs(4);

        let mut status_update: Option<String> = None;

        if any_supported && (is_dirty || targets_changed || heartbeat_due) {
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
                    "EC/Driver Write Rejected (Try Admin/Root)".to_string()
                });
            }
        }

        // Poll live fan RPMs / duty % once per second
        let mut polled = None;
        if last_rpm_poll.elapsed() >= Duration::from_millis(900) {
            last_rpm_poll = Instant::now();
            polled = Some(backend.read_status());
        }

        {
            let mut t = telemetry.lock().unwrap();
            if let Some(rd) = polled {
                t.cpu_rpm = rd.cpu_rpm;
                t.gpu_rpm = rd.gpu_rpm;
                t.cpu_pct_readback = rd.cpu_pct;
                t.gpu_pct_readback = rd.gpu_pct;
            }
            t.cpu_effective_pct = eff_cpu;
            t.gpu_effective_pct = eff_gpu;
            t.cpu_safe_min_pct = safe_cpu;
            t.gpu_safe_min_pct = safe_gpu;
            t.cpu_safety_clamped = !snap.cpu_auto && backend.cpu_supported && clamp_cpu;
            t.gpu_safety_clamped = !snap.gpu_auto && backend.gpu_supported && clamp_gpu;
            if let Some(st) = status_update {
                t.last_status = st;
            }
        }

        thread::sleep(Duration::from_millis(65));
    }
}
