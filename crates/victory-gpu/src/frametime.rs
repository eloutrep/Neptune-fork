//! A frametime dump (`VICTORY_FRAMETIME_DUMP`): one CSV row per summary
//! interval, with the frame time and the buckets `host.rs` already measures
//! (preparing, copies, textures, GPU, copy-back, heap-buffer passes, texture
//! refreshes, the passes over the card's copies), plus the worst and average
//! frame over the interval, measured at every present.
//!
//! `VICTORY_FRAMETIME_DUMP=<path>` writes it there; `=1` writes
//! `<cache>\frametime.csv` (the app points this at Victory's cache folder;
//! `%TEMP%\victory-frametime.csv` if it did not). The file is truncated at
//! the first row.
//! This is deliberately release-buildable (no `diagnostics` feature): the
//! frames it is meant to explain are the slow ones.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static ENABLED: OnceLock<bool> = OnceLock::new();
static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
/// Where `=1` writes; the app points this at Victory's cache folder.
static DEFAULT_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
static FILE: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
static METADATA: OnceLock<String> = OnceLock::new();
static BUILD_LABEL: OnceLock<String> = OnceLock::new();

/// The title build the app identified (`<label> (<hash>)`), for the header.
pub fn use_build_label(label: String) {
    let _ = BUILD_LABEL.set(label);
}

/// Points `VICTORY_FRAMETIME_DUMP=1` at `path` (the app passes
/// `<cache>\frametime.csv`). Call before the first presented frame.
pub fn use_dump_path(path: PathBuf) {
    let _ = DEFAULT_PATH.set(Some(path));
}

/// When the previous present happened and how long the frames since the
/// last summary took (microseconds, and a count).
static LAST: Mutex<Option<Instant>> = Mutex::new(None);
static MAX_US: AtomicU64 = AtomicU64::new(0);
static SUM_US: AtomicU64 = AtomicU64::new(0);
static COUNT: AtomicU64 = AtomicU64::new(0);

fn enabled() -> bool {
    *ENABLED.get_or_init(|| {
        let Some(value) = std::env::var_os("VICTORY_FRAMETIME_DUMP") else {
            return false;
        };
        if value.is_empty() {
            return false;
        }
        let path = if value.to_str() == Some("1") {
            DEFAULT_PATH
                .get()
                .and_then(Option::as_ref)
                .cloned()
                .unwrap_or_else(|| std::env::temp_dir().join("victory-frametime.csv"))
        } else {
            PathBuf::from(value)
        };
        let _ = PATH.set(Some(path));
        true
    })
}

fn file() -> Option<&'static Mutex<std::fs::File>> {
    FILE.get_or_init(|| {
        if !enabled() {
            return None;
        }
        let path = PATH.get().and_then(Option::as_ref)?;
        match std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)
        {
            Ok(mut file) => {
                let _ = file.write_all(metadata().as_bytes());
                let _ = file.write_all(HEADER.as_bytes());
                let _ = file.flush();
                tracing::info!(path = %path.display(), "frametime dump");
                PARTS_ON.store(true, Ordering::Relaxed);
                Some(Mutex::new(file))
            }
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "no frametime dump");
                None
            }
        }
    })
    .as_ref()
}

const HEADER: &str = "t_ms,frame,frames,fps,ms_per_frame,frame_ms_max,frame_ms_avg,\
cpu_prepare_ms,gpu_ms,gpu_pct,copies_ms,copies_mb,textures_ms,textures_mb,\
copyback_ms,copyback_mb,draws,dropped,making,indirect,heap_passes,heap_ms,\
texture_refresh_ms,card_passes,card_compares,card_sent_mb,card_ranges,\
card_pieces,card_fetched,card_fetched_mb,card_waits,card_wait_ms,\
twins_into_depth,twins_into_colour,depth_planes,ram_mb,cpu_pct,\
input_age_ms,input_age_ms_max,present_to_display_ms,queued_presents,\
title_write_ms,title_write_calls,title_write_mb,title_read_ms,title_read_calls,title_read_mb,\
guards_ms,guards_calls,\
input_to_display_ms,input_to_display_pipelined_ms,refresh_ms\n";

/// The `#` block a dump starts with: the machine and the switches, so a file
/// from another PC can be compared and reproduced. `pandas.read_csv(...,
/// comment='#')` skips it.
fn metadata() -> &'static str {
    METADATA.get_or_init(|| {
        let mut out = String::from("# victory frametime dump\n");
        out.push_str(&format!("# version: {}\n", env!("CARGO_PKG_VERSION")));
        if let Some(build) = BUILD_LABEL.get() {
            out.push_str(&format!("# game: {build}\n"));
        }
        #[cfg(windows)]
        {
            let cpu = registry_string(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")
                .map(|name| name.trim().to_owned())
                .unwrap_or_else(|| {
                    std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| "unknown".into())
                });
            let logical = std::thread::available_parallelism().map_or(0, |n| n.get());
            out.push_str(&format!("# cpu: {cpu} ({logical} logical processors)\n"));
            if let Some((gpu, vram)) = crate::host::adapter_summary() {
                out.push_str(&format!("# gpu: {gpu} ({} MiB dedicated)\n", vram >> 20));
            }
            let gpu_name = crate::host::adapter_summary().map(|(name, _)| name);
            if let Some(driver) = display_driver_version(gpu_name.as_deref()) {
                out.push_str(&format!("# driver: {driver}\n"));
            }
            if let Some(total) = total_ram_mib() {
                out.push_str(&format!("# ram: {total} MiB\n"));
            }
            let product = registry_string(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "ProductName");
            let build = registry_string(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuild");
            let release = registry_string(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "DisplayVersion");
            // Windows 11 keeps "Windows 10 ..." in `ProductName`.
            let mut product = product.unwrap_or_default();
            if build.as_deref().and_then(|b| b.parse::<u32>().ok()).is_some_and(|b| b >= 22_000) {
                product = product.replace("Windows 10", "Windows 11");
            }
            if !product.is_empty() || build.is_some() {
                out.push_str(&format!(
                    "# os: {product}{}{}\n",
                    release.map(|r| format!(" {r}")).unwrap_or_default(),
                    build.map(|b| format!(" (build {b})")).unwrap_or_default()
                ));
            }
            let board = match (
                registry_string(r"HARDWARE\DESCRIPTION\System\BIOS", "BaseBoardManufacturer"),
                registry_string(r"HARDWARE\DESCRIPTION\System\BIOS", "BaseBoardProduct"),
            ) {
                (Some(m), Some(p)) => Some(format!("{m} {p}")),
                (Some(m), None) => Some(m),
                (None, Some(p)) => Some(p),
                _ => None,
            };
            if let Some(board) = board {
                out.push_str(&format!("# board: {board}\n"));
            }
            use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
            // SAFETY: a plain query of the primary display's size.
            let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
            if w > 0 && h > 0 {
                out.push_str(&format!("# display: {w}x{h}\n"));
            }
        }
        // (Neptune) A dump is made to be posted: of a switch that names a file or a folder
        // (`VICTORY_FSR_DLL`, the dump's own path) only the last part is written, not where
        // it lies on this PC.
        let shown = |value: String| match value.rfind(['/', std::path::MAIN_SEPARATOR]) {
            Some(at) => format!("...{}", &value[at..]),
            None => value,
        };
        let mut switches: Vec<String> = std::env::vars()
            .filter(|(key, value)| key.starts_with("VICTORY_") && !value.is_empty())
            .map(|(key, value)| format!("{key}={}", shown(value)))
            .collect();
        switches.sort();
        if !switches.is_empty() {
            out.push_str(&format!("# switches: {}\n", switches.join(" ")));
        }
        out
    })
}

/// A `REG_SZ` value under `HKLM`, or `None`.
#[cfg(windows)]
fn registry_string(subkey: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW,
    };
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let (subkey, value) = (wide(subkey), wide(value));
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    let mut bytes = 0u32;
    // SAFETY: a size query, then a read into a buffer of that size.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            value.as_ptr(),
            flags,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut bytes,
        )
    };
    if status != 0 || bytes == 0 {
        return None;
    }
    let mut buffer = vec![0u16; (bytes as usize).div_ceil(2)];
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            value.as_ptr(),
            flags,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let len = (bytes as usize / 2).saturating_sub(1).min(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..len]))
}

/// Total physical RAM, in MiB.
#[cfg(windows)]
fn total_ram_mib() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    let ok = unsafe { GlobalMemoryStatusEx(&mut m) } != 0;
    ok.then_some(m.ullTotalPhys >> 20)
}

/// The display class key's driver version; for NVIDIA also the public number
/// (`32.0.16.2124` -> `621.24`), which is what people quote. The class has a
/// subkey per display adapter (`0000`, `0001`, ...), so match `DriverDesc`
/// against the DXGI adapter rather than assuming `0000`.
#[cfg(windows)]
fn display_driver_version(gpu: Option<&str>) -> Option<String> {
    const CLASS: &str =
        r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let gpu = gpu?.to_ascii_lowercase();
    let mut fallback = None;
    for index in 0..16 {
        let key = format!(r"{CLASS}\{index:04}");
        let Some(desc) = registry_string(&key, "DriverDesc") else {
            continue;
        };
        if desc.is_empty() {
            continue;
        }
        let desc = desc.to_ascii_lowercase();
        let nvidia = desc.contains("nvidia");
        if index == 0 {
            fallback = registry_string(&key, "DriverVersion");
        }
        let matches =
            desc == gpu || desc.contains(&gpu) || gpu.contains(&desc) || (nvidia && gpu.contains("nvidia"));
        if !matches {
            continue;
        }
        let version = registry_string(&key, "DriverVersion")?;
        if nvidia
            && let Some(public) = nvidia_driver_number(&version)
        {
            return Some(format!("{public} ({version})"));
        }
        return Some(version);
    }
    fallback
}

/// `32.0.16.2124` -> `621.24`: the last five digits of the third and fourth
/// parts.
#[cfg(windows)]
fn nvidia_driver_number(windows: &str) -> Option<String> {
    let mut parts = windows.split('.');
    let _major = parts.next()?;
    let _minor = parts.next()?;
    let third = parts.next()?;
    let fourth = parts.next()?;
    let digits: String = format!("{third}{fourth}")
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    let tail = digits.get(digits.len().checked_sub(5)?..)?;
    Some(format!("{}.{}", &tail[..3], &tail[3..]))
}

/// Times one presented frame. Called for every present, before the frame
/// summary's own one-second gate, so a slow frame is seen even when the
/// summary is not printed.
pub(crate) fn tick() {
    if !enabled() {
        return;
    }
    let now = Instant::now();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(previous) = *last {
        let micros = now.duration_since(previous).as_micros() as u64;
        MAX_US.fetch_max(micros, Ordering::Relaxed);
        SUM_US.fetch_add(micros, Ordering::Relaxed);
        COUNT.fetch_add(1, Ordering::Relaxed);
    }
    *last = Some(now);
}

// ---- Latency -------------------------------------------------------------
//
// Three figures per interval, all taken without waiting for the GPU:
//
// * `input_age_ms`: right before a `Present` call, how long ago the title
//   first read input (`IGameInput::GetCurrentReading`) since the previous
//   present. A lower bound of input-to-present: an engine that simulates
//   frame N+1 while frame N renders reads its input a frame earlier than
//   this shows, and the host pad is polled every 8 ms on top
//   (`gameinput.rs`, `POLL`).
// * `present_to_display_ms`: from right before our `Present` call to the
//   vblank DXGI reports the frame shown at (`GetFrameStatistics`,
//   `SyncQPCTime`). A `Present` that blocks counts inside it.
// * `queued_presents`: presents sent and not yet shown, after each present.
//
// One clock for all three: QPC, the clock `SyncQPCTime` is on. The instant
// "before the present" is taken once ([`before_present`]), before the
// `Present` call and before any wait that follows it, and used for both.
//
// Their sum, `input_age_ms + present_to_display_ms`, is an estimated
// input-to-photon lower bound; the scan-out and the display add the rest.

/// Frames presented since the start, dump or no dump: what a stall watch looks at
/// (`victory_loader::dump_stacks_on_stall`).
static PRESENTED: AtomicU64 = AtomicU64::new(0);

/// Counts a presented frame (every present, whether the dump is on or not).
pub(crate) fn count_present() {
    PRESENTED.fetch_add(1, Ordering::Relaxed);
}

/// Frames presented since the start.
pub fn presents() -> u64 {
    PRESENTED.load(Ordering::Relaxed)
}

/// QPC when the title first read input since the previous present (0: none).
static INPUT_READ_QPC: AtomicU64 = AtomicU64::new(0);
static INPUT_AGE_SUM_US: AtomicU64 = AtomicU64::new(0);
static INPUT_AGE_MAX_US: AtomicU64 = AtomicU64::new(0);
static INPUT_AGE_N: AtomicU64 = AtomicU64::new(0);
static DISPLAY_SUM_US: AtomicU64 = AtomicU64::new(0);
static DISPLAY_N: AtomicU64 = AtomicU64::new(0);
static QUEUED_SUM: AtomicU64 = AtomicU64::new(0);
static QUEUED_N: AtomicU64 = AtomicU64::new(0);

/// The title read input (called from the HLE's `GetCurrentReading`). Keeps
/// the first read since the previous present; one atomic when the dump is on.
pub fn input_read() {
    if !enabled() {
        return;
    }
    let now = qpc().0.max(1) as u64;
    let _ = INPUT_READ_QPC.compare_exchange(0, now, Ordering::Relaxed, Ordering::Relaxed);
}

/// One present noted in [`Presents`]: QPC right before its `Present` call,
/// the first input read since the previous present (0: none), and the one
/// before that (the previous present's), all on QPC.
#[derive(Clone, Copy)]
struct Noted {
    id: u32,
    at: i64,
    read: i64,
    read_before: i64,
}

/// Recent presents, and what DXGI's statistics said last.
struct Presents {
    ring: [Noted; 16],
    next: usize,
    /// The last present count whose display time was taken.
    shown: u32,
    /// The present count last noted in `ring`: a `Present` that failed does
    /// not advance it, and is not noted twice.
    noted: u32,
    /// The input read noted with the previous present (for `read_before`).
    last_read: i64,
    /// The last statistics' vblank: (`SyncRefreshCount`, `SyncQPCTime`).
    last_sync: (u32, i64),
    /// The display's refresh period in QPC ticks, from successive
    /// statistics (0: not known yet).
    period: i64,
}

static PRESENTS: Mutex<Presents> = Mutex::new(Presents {
    ring: [Noted { id: 0, at: 0, read: 0, read_before: 0 }; 16],
    next: 0,
    shown: 0,
    noted: 0,
    last_read: 0,
    last_sync: (0, 0),
    period: 0,
});

/// When the frame of `stats.PresentCount` reached the screen, on QPC.
/// `SyncQPCTime` is the time of vblank `SyncRefreshCount`, the latest one;
/// the frame was shown at vblank `PresentRefreshCount`, which may be earlier,
/// so the refresh periods between them are taken off. `None` while the
/// period is not known and they differ.
fn shown_at(stats: &windows::Win32::Graphics::Dxgi::DXGI_FRAME_STATISTICS, period: i64) -> Option<i64> {
    let behind = i64::from(stats.SyncRefreshCount.wrapping_sub(stats.PresentRefreshCount) as i32);
    match behind {
        0 => Some(stats.SyncQPCTime),
        b if b > 0 && period > 0 => Some(stats.SyncQPCTime - b * period),
        _ => None,
    }
}

/// The refresh period from two statistics' vblanks (QPC ticks), folded into
/// `period` (a slow average, so one late report does not move it far).
fn fold_period(period: i64, last: (u32, i64), now: (u32, i64)) -> i64 {
    let refreshes = i64::from(now.0.wrapping_sub(last.0) as i32);
    if last.1 == 0 || refreshes <= 0 || now.1 <= last.1 {
        return period;
    }
    let one = (now.1 - last.1) / refreshes;
    if one <= 0 {
        period
    } else if period == 0 {
        one
    } else {
        (period * 7 + one) / 8
    }
}

/// The instant right before a `Present` call ([`before_present`]), on QPC.
#[derive(Clone, Copy)]
pub(crate) struct BeforePresent(i64);

/// Takes the instant right before a `Present` call; `None` while the dump is
/// off. Call it before `Present` and before any wait around it.
pub(crate) fn before_present() -> Option<BeforePresent> {
    enabled().then(|| BeforePresent(qpc().0))
}

/// QPC ticks as microseconds.
fn qpc_us(ticks: i64, freq: i64) -> u64 {
    (i128::from(ticks.max(0)) * 1_000_000 / i128::from(freq.max(1))) as u64
}

fn qpc() -> (i64, i64) {
    use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    static FREQ: OnceLock<i64> = OnceLock::new();
    let freq = *FREQ.get_or_init(|| {
        let mut f = 0;
        // SAFETY: a valid out pointer.
        unsafe { QueryPerformanceFrequency(&mut f) };
        f.max(1)
    });
    let mut now = 0;
    // SAFETY: a valid out pointer.
    unsafe { QueryPerformanceCounter(&mut now) };
    (now, freq)
}

/// Right after `Present` on `swap_chain` (and before any wait that follows
/// it): notes the present at `before` ([`before_present`]), the input age at
/// that instant, and the display time of the newest frame DXGI reports
/// shown. No GPU wait.
pub(crate) fn presented(swap_chain: &windows::Win32::Graphics::Dxgi::IDXGISwapChain3, before: Option<BeforePresent>) {
    let Some(BeforePresent(now)) = before else {
        return;
    };
    let freq = qpc().1;
    // The title's first input read since the previous present: its age at the present.
    let read = INPUT_READ_QPC.swap(0, Ordering::Relaxed) as i64;
    if read != 0 {
        let age = qpc_us(now - read, freq);
        INPUT_AGE_SUM_US.fetch_add(age, Ordering::Relaxed);
        INPUT_AGE_MAX_US.fetch_max(age, Ordering::Relaxed);
        INPUT_AGE_N.fetch_add(1, Ordering::Relaxed);
    }
    // SAFETY: plain queries on a live swap chain.
    let (id, stats) = unsafe {
        let id = swap_chain.GetLastPresentCount().unwrap_or(0);
        let mut stats = windows::Win32::Graphics::Dxgi::DXGI_FRAME_STATISTICS::default();
        // Fails until a frame has been shown, and when the statistics are
        // disjoint (a mode change); then only the present is noted.
        let ok = swap_chain.GetFrameStatistics(&mut stats).is_ok();
        (id, ok.then_some(stats))
    };
    let mut p = PRESENTS.lock().unwrap_or_else(|e| e.into_inner());
    if id != 0 && id != p.noted {
        let slot = p.next % p.ring.len();
        p.ring[slot] = Noted { id, at: now, read, read_before: p.last_read };
        p.next = p.next.wrapping_add(1);
        p.noted = id;
        p.last_read = read;
    }
    let Some(stats) = stats else {
        return;
    };
    QUEUED_SUM.fetch_add(u64::from(id.saturating_sub(stats.PresentCount)), Ordering::Relaxed);
    QUEUED_N.fetch_add(1, Ordering::Relaxed);
    let sync = (stats.SyncRefreshCount, stats.SyncQPCTime);
    if sync != p.last_sync {
        p.period = fold_period(p.period, p.last_sync, sync);
        p.last_sync = sync;
    }
    if p.period > 0 {
        REFRESH_SUM_US.fetch_add(qpc_us(p.period, freq), Ordering::Relaxed);
        REFRESH_N.fetch_add(1, Ordering::Relaxed);
    }
    if stats.PresentCount == 0 || stats.PresentCount == p.shown {
        return;
    }
    p.shown = stats.PresentCount;
    let Some(shown) = shown_at(&stats, p.period) else {
        return;
    };
    let Some(&frame) = p.ring.iter().find(|f| f.id == stats.PresentCount && f.at != 0) else {
        return;
    };
    if shown < frame.at {
        return;
    }
    DISPLAY_SUM_US.fetch_add(qpc_us(shown - frame.at, freq), Ordering::Relaxed);
    DISPLAY_N.fetch_add(1, Ordering::Relaxed);
    // Input to the screen, two bounds (which read fed which frame is the
    // title's own business): the read since the previous present (no
    // pipelining between the title's simulation and its rendering), and the
    // read one present earlier (one frame of it, as engines commonly have).
    for (read, sum, n) in [(frame.read, &PHOTON_SUM_US, &PHOTON_N), (frame.read_before, &PHOTON_NEXT_SUM_US, &PHOTON_NEXT_N)] {
        if read != 0 && shown >= read {
            sum.fetch_add(qpc_us(shown - read, freq), Ordering::Relaxed);
            n.fetch_add(1, Ordering::Relaxed);
        }
    }
}

static PHOTON_SUM_US: AtomicU64 = AtomicU64::new(0);
static PHOTON_N: AtomicU64 = AtomicU64::new(0);
static PHOTON_NEXT_SUM_US: AtomicU64 = AtomicU64::new(0);
static PHOTON_NEXT_N: AtomicU64 = AtomicU64::new(0);
static REFRESH_SUM_US: AtomicU64 = AtomicU64::new(0);
static REFRESH_N: AtomicU64 = AtomicU64::new(0);

/// (input_to_display_ms, input_to_display_pipelined_ms, refresh_ms) over the
/// interval, averages; resets them. NaN where nothing was measured.
fn take_photon() -> (f64, f64, f64) {
    let avg = |sum: &AtomicU64, n: &AtomicU64| {
        let (s, n) = (sum.swap(0, Ordering::Relaxed), n.swap(0, Ordering::Relaxed));
        if n == 0 { f64::NAN } else { s as f64 / n as f64 / 1000.0 }
    };
    (avg(&PHOTON_SUM_US, &PHOTON_N), avg(&PHOTON_NEXT_SUM_US, &PHOTON_NEXT_N), avg(&REFRESH_SUM_US, &REFRESH_N))
}

/// (input_age_ms avg, input_age_ms max, present_to_display_ms avg,
/// queued_presents avg) over the interval; resets them. NaN where nothing
/// was measured, so an empty interval is not read as zero latency.
fn take_latency() -> (f64, f64, f64, f64) {
    let avg = |sum: &AtomicU64, n: &AtomicU64, scale: f64| {
        let (s, n) = (sum.swap(0, Ordering::Relaxed), n.swap(0, Ordering::Relaxed));
        if n == 0 { f64::NAN } else { s as f64 / n as f64 / scale }
    };
    let input_n = INPUT_AGE_N.load(Ordering::Relaxed);
    let input_max = INPUT_AGE_MAX_US.swap(0, Ordering::Relaxed) as f64 / 1000.0;
    let input = avg(&INPUT_AGE_SUM_US, &INPUT_AGE_N, 1000.0);
    let display = avg(&DISPLAY_SUM_US, &DISPLAY_N, 1000.0);
    let queued = avg(&QUEUED_SUM, &QUEUED_N, 1.0);
    (input, if input_n == 0 { f64::NAN } else { input_max }, display, queued)
}

// ---- Where copy-back time goes ------------------------------------------
//
// Timed for every caller, not only the copy-back, while the dump is on:
// * `TitleWrite`: `host::write_mapped`, host bytes into title memory through
//   the kernel (`NtWriteVirtualMemory` / `WriteProcessMemory`);
// * `TitleRead`: `host::read_into`, title memory read (plain copy, or the
//   kernel's read where a page is missing);
// * `Guards`: `watch::writing`, the guards opened before such a write.
// Per frame: ms, calls, MB.

/// A timed part of the copy-back ([`part_start`], [`part_end`]).
#[derive(Clone, Copy)]
pub(crate) enum Part {
    TitleWrite = 0,
    TitleRead = 1,
    Guards = 2,
}

/// Per part: microseconds, calls, bytes.
static PARTS: [[AtomicU64; 3]; 3] = [const { [const { AtomicU64::new(0) }; 3] }; 3];

/// Set once the dump's file is open: a plain load, so timing never runs the dump's lazy
/// set-up (environment, allocation) from whatever thread or handler reads title memory.
static PARTS_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The start of a timed part, `None` while the dump is off (then nothing is timed).
pub(crate) fn part_start() -> Option<Instant> {
    PARTS_ON.load(Ordering::Relaxed).then(Instant::now)
}

/// Ends a part [`part_start`] began, of `bytes` bytes.
pub(crate) fn part_end(part: Part, started: Option<Instant>, bytes: usize) {
    let Some(started) = started else {
        return;
    };
    let p = &PARTS[part as usize];
    p[0].fetch_add(started.elapsed().as_micros() as u64, Ordering::Relaxed);
    p[1].fetch_add(1, Ordering::Relaxed);
    p[2].fetch_add(bytes as u64, Ordering::Relaxed);
}

/// Per part, per frame over `frames`: (ms, calls, MB); resets them.
fn take_parts(frames: f64) -> [(f64, f64, f64); 3] {
    let frames = if frames > 0.0 { frames } else { f64::NAN };
    std::array::from_fn(|i| {
        let [us, calls, bytes] = [0, 1, 2].map(|k| PARTS[i][k].swap(0, Ordering::Relaxed) as f64);
        (us / 1e3 / frames, calls / frames, bytes / 1e6 / frames)
    })
}

/// The worst and average frame in the interval, in milliseconds, and how
/// many frames were timed; resets them.
pub(crate) fn take_interval() -> (f64, f64, u64) {
    let max = MAX_US.swap(0, Ordering::Relaxed) as f64 / 1000.0;
    let sum = SUM_US.swap(0, Ordering::Relaxed) as f64 / 1000.0;
    let count = COUNT.swap(0, Ordering::Relaxed);
    let avg = if count > 0 {
        sum / count as f64
    } else {
        0.0
    };
    (max, avg, count)
}

/// One summary interval's figures: times per frame in ms, sizes per frame in
/// MB, counts per frame.
#[derive(Default)]
pub(crate) struct Row {
    pub frame: u64,
    pub frames: f64,
    pub fps: f64,
    pub ms: f64,
    pub frame_ms_max: f64,
    pub frame_ms_avg: f64,
    pub cpu_prepare_ms: f64,
    pub gpu_ms: f64,
    pub gpu_pct: f64,
    pub copies_ms: f64,
    pub copies_mb: f64,
    pub textures_ms: f64,
    pub textures_mb: f64,
    pub copyback_ms: f64,
    pub copyback_mb: f64,
    pub draws: f64,
    pub dropped: f64,
    pub making: f64,
    pub indirect: f64,
    pub heap_passes: f64,
    pub heap_ms: f64,
    pub texture_refresh_ms: f64,
    pub card_passes: f64,
    pub card_compares: f64,
    pub card_sent_mb: f64,
    pub card_ranges: f64,
    pub card_pieces: f64,
    pub card_fetched: f64,
    pub card_fetched_mb: f64,
    pub card_waits: f64,
    pub card_wait_ms: f64,
    pub twins_into_depth: f64,
    pub twins_into_colour: f64,
    pub depth_planes: f64,
    pub ram_mb: f64,
    pub cpu_pct: f64,
}

/// Appends `r` when the dump is on.
pub(crate) fn record(r: &Row) {
    let Some(file) = file() else {
        return;
    };
    let t_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let (input_age_ms, input_age_ms_max, present_to_display_ms, queued_presents) = take_latency();
    let mut file = file.lock().unwrap_or_else(|e| e.into_inner());
    let _ = write!(
        file,
        "{t_ms},{frame},{frames:.3},{fps:.3},{ms:.3},{max:.3},{avg:.3},\
         {cpu:.3},{gpu:.3},{gpu_pct:.3},{copies_ms:.3},{copies_mb:.3},\
         {textures_ms:.3},{textures_mb:.3},{copyback_ms:.3},{copyback_mb:.3},\
         {draws:.3},{dropped:.3},{making:.3},{indirect:.3},{heap_passes:.3},{heap_ms:.3},\
         {texture_refresh_ms:.3},{card_passes:.3},{card_compares:.3},{card_sent_mb:.3},\
         {card_ranges:.3},{card_pieces:.3},{card_fetched:.3},{card_fetched_mb:.3},\
         {card_waits:.3},{card_wait_ms:.3},{twins_into_depth:.3},{twins_into_colour:.3},\
         {depth_planes:.3},{ram_mb:.3},{cpu_pct:.3}",
        frame = r.frame,
        frames = r.frames,
        fps = r.fps,
        ms = r.ms,
        max = r.frame_ms_max,
        avg = r.frame_ms_avg,
        cpu = r.cpu_prepare_ms,
        gpu = r.gpu_ms,
        gpu_pct = r.gpu_pct,
        copies_ms = r.copies_ms,
        copies_mb = r.copies_mb,
        textures_ms = r.textures_ms,
        textures_mb = r.textures_mb,
        copyback_ms = r.copyback_ms,
        copyback_mb = r.copyback_mb,
        draws = r.draws,
        dropped = r.dropped,
        making = r.making,
        indirect = r.indirect,
        heap_passes = r.heap_passes,
        heap_ms = r.heap_ms,
        texture_refresh_ms = r.texture_refresh_ms,
        card_passes = r.card_passes,
        card_compares = r.card_compares,
        card_sent_mb = r.card_sent_mb,
        card_ranges = r.card_ranges,
        card_pieces = r.card_pieces,
        card_fetched = r.card_fetched,
        card_fetched_mb = r.card_fetched_mb,
        card_waits = r.card_waits,
        card_wait_ms = r.card_wait_ms,
        twins_into_depth = r.twins_into_depth,
        twins_into_colour = r.twins_into_colour,
        depth_planes = r.depth_planes,
        ram_mb = r.ram_mb,
        cpu_pct = r.cpu_pct,
    );
    let [w, rd, g] = take_parts(r.frames);
    let (photon, photon_pipelined, refresh_ms) = take_photon();
    let _ = writeln!(
        file,
        ",{input_age_ms:.3},{input_age_ms_max:.3},{present_to_display_ms:.3},{queued_presents:.3},\
         {:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},\
         {photon:.3},{photon_pipelined:.3},{refresh_ms:.3}",
        w.0, w.1, w.2, rd.0, rd.1, rd.2, g.0, g.1
    );
    let _ = file.flush();
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Dxgi::DXGI_FRAME_STATISTICS;

    fn stats(present_refresh: u32, sync_refresh: u32, sync_qpc: i64) -> DXGI_FRAME_STATISTICS {
        DXGI_FRAME_STATISTICS {
            PresentCount: 7,
            PresentRefreshCount: present_refresh,
            SyncRefreshCount: sync_refresh,
            SyncQPCTime: sync_qpc,
            SyncGPUTime: 0,
        }
    }

    /// The frame was shown at `PresentRefreshCount`, not at the latest vblank
    /// the statistics report: the refreshes between are taken off.
    #[test]
    fn shown_at_takes_off_the_refreshes_after_the_frame() {
        // Shown at the vblank reported: that vblank's time.
        assert_eq!(shown_at(&stats(100, 100, 5_000_000), 0), Some(5_000_000));
        // Shown 3 refreshes before the vblank reported, period 166,667 ticks (60 Hz at 10 MHz).
        assert_eq!(shown_at(&stats(97, 100, 5_000_000), 166_667), Some(5_000_000 - 3 * 166_667));
        // Period not known yet and the counts differ: no answer rather than a wrong one.
        assert_eq!(shown_at(&stats(97, 100, 5_000_000), 0), None);
        // Counts that wrap around u32.
        assert_eq!(shown_at(&stats(u32::MAX, 1, 1_000_000), 100), Some(1_000_000 - 2 * 100));
        // A present refresh count ahead of the sync one is inconsistent: no answer.
        assert_eq!(shown_at(&stats(101, 100, 5_000_000), 100), None);
    }

    #[test]
    fn the_refresh_period_comes_from_successive_vblanks() {
        // First pair: the period is the step.
        assert_eq!(fold_period(0, (100, 1_000_000), (103, 1_500_000)), 166_666);
        // No previous vblank, no step forward, or time going back: unchanged.
        assert_eq!(fold_period(0, (0, 0), (103, 1_500_000)), 0);
        assert_eq!(fold_period(166_666, (103, 1_500_000), (103, 1_500_000)), 166_666);
        assert_eq!(fold_period(166_666, (103, 1_500_000), (104, 1_400_000)), 166_666);
        // Later steps move it slowly (an eighth of the difference).
        assert_eq!(fold_period(160_000, (100, 0x10), (101, 0x10 + 168_000)), 161_000);
    }
}
