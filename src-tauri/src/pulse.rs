//! Something hidden. Its switch in the settings says "Easter Egg" and nothing more, and it is
//! written down nowhere else.
//!
//! Four quick taps on Q while the desktop itself is in front put a window over the display
//! under the pointer that draws the sound as spikes from its edges, and lay a bass boost over
//! whatever is playing. Four more taps end it; so does a fullscreen app coming to the front.
//!
//! The sound: NOVA picks the app that plays loudest right now (the music), asks Windows for
//! that app's sound alone (process loopback), turns the app itself down and plays its sound
//! again with the lows lifted. So the boost is in the song, not a second bass beside it, and
//! nothing else is touched: not the microphone's monitor, not a call, not Windows' sounds.
//! The picture (a spectrum and the beat, sixty times a second) comes from the same sound.
//! When it ends, or the app falls silent, the app gets its own volume back; what a crash
//! leaves turned down is turned up again at NOVA's next start.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};

pub const LABEL: &str = "pulse";
const EVENT_FRAME: &str = "pulse:frame";
const EVENT_BYE: &str = "pulse:bye";
const SETTING: &str = "nova.pulse.enabled";

/// How many taps, and how close together.
const TAPS: usize = 4;
const TAP_WINDOW: Duration = Duration::from_millis(1200);
/// The page says goodbye before its window goes.
const GOODBYE: Duration = Duration::from_millis(700);

/// What the page draws: this many bars from low to high.
const BANDS: usize = 48;
const RATE: f32 = 48_000.0;
const FFT_SIZE: usize = 2048;
/// The boost: what lies below this is added to the sound again, this many times over
/// (3 times on top is +12 dB at the very bottom).
const LOWS_BELOW: f32 = 120.0;
const SHELF: f32 = 3.0;
/// Room made for the lifted bass, so the limiter only has to catch the peaks.
const HEADROOM: f32 = 0.7;

static ENABLED: AtomicBool = AtomicBool::new(true);
/// The stop switch of what is running; None while nothing is.
static RUNNING: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
/// How many sound threads are still at work: one more moment after the stop, until the app
/// they turned down has its volume back.
static AT_WORK: AtomicUsize = AtomicUsize::new(0);
/// Longest wait for that when NOVA ends (it takes about 50 ms).
const HAND_BACK: Duration = Duration::from_millis(1500);

fn running() -> std::sync::MutexGuard<'static, Option<Arc<AtomicBool>>> {
    RUNNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One moment of the sound, the way the page gets it.
#[derive(Debug, Clone, Serialize, PartialEq)]
struct Frame {
    /// 0 to 1 per band, low to high.
    bands: Vec<f32>,
    /// How strong the lows are right now, 0 to 1.
    bass: f32,
    /// True at the moment a bass hit lands.
    beat: bool,
}

/// Counts taps that come quickly after one another.
#[derive(Default)]
struct Taps(VecDeque<Instant>);

impl Taps {
    /// A tap at `now`; true when it completes the run, which then starts over.
    fn press(&mut self, now: Instant) -> bool {
        while self.0.front().is_some_and(|first| now.duration_since(*first) > TAP_WINDOW) {
            self.0.pop_front();
        }
        self.0.push_back(now);
        let done = self.0.len() >= TAPS;
        if done {
            self.0.clear();
        }
        done
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}

/// In-place FFT of a power-of-two length.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -2.0 * std::f32::consts::PI / len as f32;
        let (step_re, step_im) = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let (mut turn_re, mut turn_im) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (odd_re, odd_im) = (re[b] * turn_re - im[b] * turn_im, re[b] * turn_im + im[b] * turn_re);
                re[b] = re[a] - odd_re;
                im[b] = im[a] - odd_im;
                re[a] += odd_re;
                im[a] += odd_im;
                (turn_re, turn_im) = (turn_re * step_re - turn_im * step_im, turn_re * step_im + turn_im * step_re);
            }
        }
        len <<= 1;
    }
}

/// The last moments of the sound, turned into the bars of the picture.
struct Spectrum {
    ring: Vec<f32>,
    at: usize,
    window: Vec<f32>,
    window_sum: f32,
    /// The FFT bins of each band, and how much louder to draw it: music has less up high.
    bands: Vec<(usize, usize, f32)>,
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Spectrum {
    fn new() -> Self {
        let window: Vec<f32> = (0..FFT_SIZE).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FFT_SIZE as f32).cos()).collect();
        let bin = RATE / FFT_SIZE as f32;
        let (lowest, highest) = (40.0f32, 15_000.0f32);
        let edge = |i: usize| lowest * (highest / lowest).powf(i as f32 / BANDS as f32);
        let bands = (0..BANDS)
            .map(|i| {
                let from = ((edge(i) / bin).round() as usize).clamp(1, FFT_SIZE / 2 - 1);
                let to = ((edge(i + 1) / bin).round() as usize).clamp(from + 1, FFT_SIZE / 2);
                let middle = (edge(i) * edge(i + 1)).sqrt();
                (from, to, 3.0 * (middle / 1000.0).log2().max(-2.0))
            })
            .collect();
        Spectrum { ring: vec![0.0; FFT_SIZE], at: 0, window_sum: window.iter().sum(), window, bands, re: vec![0.0; FFT_SIZE], im: vec![0.0; FFT_SIZE] }
    }

    fn push(&mut self, sample: f32) {
        self.ring[self.at] = sample;
        self.at = (self.at + 1) % FFT_SIZE;
    }

    /// Nothing played for this long: the picture falls instead of freezing.
    fn push_silence(&mut self, samples: usize) {
        for _ in 0..samples.min(FFT_SIZE) {
            self.push(0.0);
        }
    }

    /// 0 to 1 per band: -60 dB and below is nothing, full scale is everything.
    fn bars(&mut self) -> Vec<f32> {
        for i in 0..FFT_SIZE {
            self.re[i] = self.ring[(self.at + i) % FFT_SIZE] * self.window[i];
            self.im[i] = 0.0;
        }
        fft(&mut self.re, &mut self.im);
        self.bands
            .iter()
            .map(|&(from, to, lift)| {
                let peak = (from..to).map(|bin| self.re[bin].hypot(self.im[bin])).fold(0.0f32, f32::max);
                let decibels = 20.0 * (2.0 * peak / self.window_sum + 1e-9).log10() + lift;
                ((decibels + 60.0) / 60.0).clamp(0.0, 1.0)
            })
            .collect()
    }
}

/// One second-order low-pass stage.
#[derive(Clone, Copy)]
struct Stage {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Stage {
    fn low_pass(below: f32, q: f32) -> Self {
        let turn = 2.0 * std::f32::consts::PI * below / RATE;
        let (sin, cos) = turn.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        Stage { b0: (1.0 - cos) / 2.0 / a0, b1: (1.0 - cos) / a0, b2: (1.0 - cos) / 2.0 / a0, a1: -2.0 * cos / a0, a2: (1.0 - alpha) / a0, z1: 0.0, z2: 0.0 }
    }

    fn run(&mut self, sample: f32) -> f32 {
        let out = self.b0 * sample + self.z1;
        self.z1 = self.b1 * sample - self.a1 * out + self.z2;
        self.z2 = self.b2 * sample - self.a2 * out;
        out
    }
}

/// One channel of the boost: the sound plus its own lows again. The lows are taken off
/// gently (second order), so they stay in step with the sound they are added to.
#[derive(Clone, Copy)]
struct BassBoost(Stage);

impl BassBoost {
    fn new() -> Self {
        BassBoost(Stage::low_pass(LOWS_BELOW, std::f32::consts::FRAC_1_SQRT_2))
    }

    /// The boosted sample, and the lows that were in it (for the beat of the picture).
    fn run(&mut self, sample: f32) -> (f32, f32) {
        let low = self.0.run(sample);
        (limit(HEADROOM * (sample + SHELF * low)), low)
    }
}

/// Leaves what is below 0.8 of full scale as it is and bends what is above softly under
/// full scale, instead of cutting it off.
fn limit(sample: f32) -> f32 {
    const KNEE: f32 = 0.8;
    let size = sample.abs();
    if size <= KNEE {
        sample
    } else {
        sample.signum() * (KNEE + (1.0 - KNEE) * ((size - KNEE) / (1.0 - KNEE)).tanh())
    }
}

/// Finds the moments the lows jump above what they were just before.
#[derive(Default)]
struct Beat {
    lately: VecDeque<f32>,
    last: Option<Instant>,
}

impl Beat {
    const REMEMBERED: usize = 43;
    const APART: Duration = Duration::from_millis(170);

    fn hit(&mut self, energy: f32, now: Instant) -> bool {
        let usual = if self.lately.is_empty() { 0.0 } else { self.lately.iter().sum::<f32>() / self.lately.len() as f32 };
        self.lately.push_back(energy);
        if self.lately.len() > Self::REMEMBERED {
            self.lately.pop_front();
        }
        let jumped = energy > 2e-4 && energy > usual * 1.6 + 1e-5;
        let rested = self.last.is_none_or(|last| now.duration_since(last) >= Self::APART);
        if jumped && rested {
            self.last = Some(now);
        }
        jumped && rested
    }
}

/// How strong the lows are, for the page: -45 dB and below is nothing.
fn bass_level(energy: f32) -> f32 {
    ((10.0 * (energy + 1e-12).log10() + 45.0) / 45.0).clamp(0.0, 1.0)
}

/// Whether the user left it switched on (it is, until they switch it off).
pub fn load_enabled(db: &crate::storage::Database) -> bool {
    db.with(|conn| crate::storage::kv_get(conn, SETTING)).ok().flatten().is_none_or(|saved| saved != "false")
}

/// Starts listening for the taps.
pub fn start<R: Runtime>(app: &AppHandle<R>, enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
    #[cfg(windows)]
    {
        let app = app.clone();
        std::thread::spawn(move || watch(&app));
    }
    // What a crash left turned down gets its volume back.
    #[cfg(windows)]
    {
        let app = app.clone();
        std::thread::spawn(move || sound::recover(&app));
    }
    // Development builds only: NOVA_PULSE_DEMO=<seconds> shows it once after the start, to
    // look at it without the taps.
    #[cfg(all(windows, debug_assertions))]
    if let Some(seconds) = std::env::var("NOVA_PULSE_DEMO").ok().and_then(|value| value.parse::<u64>().ok()) {
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(6));
            begin(&app);
            eprintln!("[NOVA] pulse demo: on for {seconds} s");
            std::thread::sleep(Duration::from_secs(seconds.min(60)));
            end(&app);
            eprintln!("[NOVA] pulse demo: off");
        });
    }
    #[cfg(not(windows))]
    let _ = app;
}

#[tauri::command]
pub async fn pulse_get_enabled() -> Result<bool, String> {
    Ok(ENABLED.load(Ordering::Relaxed))
}

#[tauri::command]
pub async fn pulse_set_enabled<R: Runtime>(app: AppHandle<R>, db: tauri::State<'_, crate::storage::Database>, enabled: bool) -> Result<bool, String> {
    db.with(|conn| crate::storage::kv_set(conn, SETTING, if enabled { "true" } else { "false" }))?;
    ENABLED.store(enabled, Ordering::Relaxed);
    if !enabled {
        end(&app);
    }
    Ok(enabled)
}

/// Ends it if it is on: the sound stops at once, the window after its goodbye.
fn end<R: Runtime>(app: &AppHandle<R>) {
    let Some(stop) = running().take() else { return };
    stop.store(true, Ordering::Relaxed);
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let _ = window.emit(EVENT_BYE, ());
    std::thread::spawn(move || {
        std::thread::sleep(GOODBYE);
        // Switched on again meanwhile: the window is in use.
        if running().is_none() {
            let _ = window.destroy();
        }
    });
}

/// NOVA ends (or installs an update, which ends it without another word): what is running
/// stops, and NOVA waits until it has put everything back.
pub fn shutdown<R: Runtime>(app: &AppHandle<R>) {
    end(app);
    let asked = Instant::now();
    while AT_WORK.load(Ordering::SeqCst) > 0 && asked.elapsed() < HAND_BACK {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Counts a sound thread in, and out again however it ends.
struct AtWork;

impl AtWork {
    fn new() -> Self {
        AT_WORK.fetch_add(1, Ordering::SeqCst);
        AtWork
    }
}

impl Drop for AtWork {
    fn drop(&mut self) {
        AT_WORK.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The volumes NOVA changed and hasn't given back, as they are written down: each app's own,
/// by Windows' name for it. One app at a time is turned down, but a crash may leave an app
/// behind that isn't playing when the next one's turn comes.
fn notes_from(raw: &str) -> BTreeMap<String, f32> {
    if let Ok(notes) = serde_json::from_str(raw) {
        return notes;
    }
    // How the first builds of 2.0 wrote it: one app, "0.8|name".
    raw.split_once('|').and_then(|(was, name)| Some((name.to_string(), was.parse().ok()?))).into_iter().collect()
}

#[cfg(windows)]
fn begin<R: Runtime>(app: &AppHandle<R>) {
    let mut slot = running();
    if slot.is_some() || !show(app) {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    *slot = Some(stop.clone());
    drop(slot);
    let (app, at_work) = (app.clone(), AtWork::new());
    std::thread::spawn(move || {
        let _at_work = at_work;
        sound::run(&app, &stop);
    });
}

/// Puts the window over the display the pointer is on, without taking the keyboard.
#[cfg(windows)]
fn show<R: Runtime>(app: &AppHandle<R>) -> bool {
    use tauri::{PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE};

    let Some((x, y, width, height)) = desk::display_under_pointer() else { return false };
    let window = match app.get_webview_window(LABEL) {
        Some(window) => window,
        None => {
            let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("pulse.html".into()))
                .title("NOVA")
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .resizable(false)
                .maximizable(false)
                .minimizable(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .focused(false)
                .focusable(false)
                .visible(false)
                .build();
            match built {
                Ok(window) => window,
                Err(error) => {
                    eprintln!("[NOVA] pulse window unavailable: {error}");
                    return false;
                }
            }
        }
    };
    crate::assistant::disable_animations(&window);
    let _ = window.set_ignore_cursor_events(true);
    let _ = window.set_position(PhysicalPosition::new(x, y));
    // One pixel short of the display: a window covering a whole display counts as a
    // fullscreen app to Windows, and NOVA would step back because of its own window.
    let _ = window.set_size(PhysicalSize::new(width as u32, (height - 1).max(1) as u32));
    // Once more: the size can change the scale when the window moved displays.
    let _ = window.set_position(PhysicalPosition::new(x, y));
    let Ok(handle) = window.hwnd() else { return false };
    // SAFETY: shows NOVA's own window without activating it, so the desktop keeps the keyboard.
    unsafe {
        let _ = ShowWindow(HWND(handle.0), SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(HWND(handle.0), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
    true
}

/// Waits for the taps. While another app is in front it looks five times a second and
/// reads no key at all; only with the desktop itself in front does it watch the one key.
#[cfg(windows)]
fn watch<R: Runtime>(app: &AppHandle<R>) {
    let mut taps = Taps::default();
    let mut was_down = false;
    loop {
        if !ENABLED.load(Ordering::Relaxed) {
            taps.clear();
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        if !desk::in_front() {
            taps.clear();
            was_down = false;
            // NOVA steps back for games: what covers the whole display ends it.
            if running().is_some() && crate::assistant::fullscreen_in_front() {
                end(app);
            }
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        let down = desk::q_down();
        if down && !was_down && taps.press(Instant::now()) {
            if running().is_some() {
                end(app);
            } else {
                begin(app);
            }
        }
        was_down = down;
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(windows)]
mod desk {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN};
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetCursorPos, GetForegroundWindow};

    /// Whether the desktop itself has the keyboard: no app, no game, no text field.
    pub fn in_front() -> bool {
        let mut class = [0u16; 64];
        // SAFETY: the buffer and its length are passed together; a null window gives 0.
        let len = unsafe { GetClassNameW(GetForegroundWindow(), &mut class) };
        matches!(String::from_utf16_lossy(&class[..len.max(0) as usize]).as_str(), "Progman" | "WorkerW")
    }

    /// Q is held, and not as part of a shortcut.
    pub fn q_down() -> bool {
        // SAFETY: reads the state of single keys.
        let held = |key: i32| unsafe { GetAsyncKeyState(key) } < 0;
        held(0x51) && ![VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|key| held(i32::from(key.0)))
    }

    /// Left, top, width and height of the display the pointer is on.
    pub fn display_under_pointer() -> Option<(i32, i32, i32, i32)> {
        let mut point = POINT::default();
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        // SAFETY: valid out pointers; `info` carries its size.
        unsafe {
            GetCursorPos(&mut point).ok()?;
            if !GetMonitorInfoW(MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
                return None;
            }
        }
        let area = info.rcMonitor;
        Some((area.left, area.top, area.right - area.left, area.bottom - area.top))
    }
}

#[cfg(windows)]
mod sound {
    use super::*;
    use std::sync::Condvar;
    use windows::core::{implement, Interface, Ref, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, ActivateAudioInterfaceAsync, AudioSessionStateActive, IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
        IAudioCaptureClient, IAudioClient, IAudioRenderClient, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT,
        AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
        AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
        WAVEFORMATEX,
    };
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, BLOB, CLSCTX_ALL, COINIT_MULTITHREADED};
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::Win32::System::Variant::VT_BLOB;

    /// 48 kHz float stereo: Windows converts to and from whatever the device runs at.
    const FORMAT: WAVEFORMATEX = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: RATE as u32, nAvgBytesPerSec: RATE as u32 * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
    /// How much sound may wait to be played (frames): more means the device stalled.
    const MOST_WAITING: usize = 9_600;
    /// Silence put in front when playing starts from nothing, so it doesn't stutter (frames).
    const CUSHION: u32 = 720;
    const FRAME_EVERY: Duration = Duration::from_millis(16);
    /// What the app's own volume is set to while NOVA plays its sound. Not zero: Windows hands
    /// out an app's sound as it is after the app's own volume (measured on Windows 11 26200 with
    /// the test at the end of this module: a tenth of the volume gave a tenth of the sound, zero
    /// gave none), so NOVA needs a rest of it to hear, and makes up for the difference.
    const TURNED_DOWN: f32 = 0.01;
    /// After turning an app down, what NOVA hears is for a moment still at the app's full
    /// volume. Made up for like the rest it would be a hundred times too loud, so nothing is
    /// played until that has passed.
    const SETTLE: Duration = Duration::from_millis(180);
    /// And a piece that comes out louder than an app can be is never played, whenever it comes
    /// (someone turned the app up again in Windows' mixer, say).
    const TOO_LOUD: f32 = 1.5;
    /// An app that stays silent this long is let go, and NOVA looks for who plays now.
    const LET_GO: Duration = Duration::from_secs(3);
    /// Where the volumes NOVA changed are written down until they are given back.
    const NOTE: &str = "nova.pulse.turned-down";

    /// Runs until told to stop: one app after the other, whoever plays.
    pub fn run<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool) {
        while !stop.load(Ordering::Relaxed) {
            // SAFETY: WASAPI on objects this thread owns; every buffer is released after use.
            if let Err(error) = unsafe { session(app, stop) } {
                eprintln!("[NOVA] pulse sound: {error}");
            }
            if !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(400));
            }
        }
    }

    /// Tells the waiting thread that Windows has answered.
    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct Answered(Arc<(Mutex<bool>, Condvar)>);

    impl IActivateAudioInterfaceCompletionHandler_Impl for Answered_Impl {
        fn ActivateCompleted(&self, _operation: Ref<IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
            let (done, signal) = &*self.0;
            *done.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
            signal.notify_all();
            Ok(())
        }
    }

    fn failed() -> windows::core::Error {
        windows::core::Error::from_hresult(windows::core::HRESULT(0x8000_4005u32 as i32))
    }

    /// The sound of one app (the process and what it started) and of nothing else.
    unsafe fn sound_of(pid: u32) -> windows::core::Result<IAudioClient> {
        let mut wanted = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 { ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE } },
        };
        // Never dropped: the blob points at something on this stack, which is not Windows' to free.
        let mut request = std::mem::ManuallyDrop::new(PROPVARIANT::default());
        // SAFETY: plain writes into the zeroed variant; the blob outlives the call below.
        unsafe {
            let inner = &mut *request.Anonymous.Anonymous;
            inner.vt = VT_BLOB;
            inner.Anonymous.blob = BLOB { cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32, pBlobData: (&raw mut wanted).cast() };
        }
        let answered = Arc::new((Mutex::new(false), Condvar::new()));
        let handler: IActivateAudioInterfaceCompletionHandler = Answered(answered.clone()).into();
        // SAFETY: valid pointers for the whole call; the handler is kept alive by Windows.
        let operation = unsafe { ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&raw const *request), &handler)? };
        let (done, signal) = &*answered;
        let waited = signal.wait_timeout_while(done.lock().unwrap_or_else(|poisoned| poisoned.into_inner()), Duration::from_secs(3), |done| !*done).unwrap_or_else(|poisoned| poisoned.into_inner());
        if !*waited.0 {
            return Err(failed());
        }
        drop(waited);
        let mut outcome = windows::core::HRESULT(0);
        let mut made: Option<windows::core::IUnknown> = None;
        // SAFETY: valid out pointers.
        unsafe { operation.GetActivateResult(&mut outcome, &mut made)? };
        outcome.ok()?;
        let client: IAudioClient = made.ok_or_else(failed)?.cast()?;
        // SAFETY: the format lives for the call.
        unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 0, 0, &FORMAT, None)? };
        Ok(client)
    }

    /// The default speakers, to play on: the client, its writer and how many frames it holds.
    unsafe fn speakers() -> windows::core::Result<(IAudioClient, IAudioRenderClient, u32)> {
        // SAFETY: COM calls on objects owned here.
        unsafe {
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IAudioClient = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 600_000, 0, &FORMAT, None)?;
            let holds = client.GetBufferSize()?;
            let writer: IAudioRenderClient = client.GetService()?;
            Ok((client, writer, holds))
        }
    }

    /// An app that plays on the default speakers.
    struct Playing {
        pid: u32,
        /// Windows' name for this app's sound on this device; the same after a restart.
        name: String,
        volume: ISimpleAudioVolume,
        /// How loud it is right now, 0 to 1.
        peak: f32,
    }

    /// The apps with sound on the default speakers: not Windows' own sounds and not NOVA.
    unsafe fn apps() -> Vec<Playing> {
        let mut found = Vec::new();
        // SAFETY: COM calls on objects owned here; the name's memory is freed after it is copied.
        unsafe {
            let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return found };
            let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else { return found };
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { return found };
            let Ok(sessions) = manager.GetSessionEnumerator() else { return found };
            for index in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(session) = sessions.GetSession(index) else { continue };
                let Ok(details) = session.cast::<IAudioSessionControl2>() else { continue };
                // S_OK means: these are Windows' own sounds.
                if details.IsSystemSoundsSession().0 == 0 {
                    continue;
                }
                let pid = details.GetProcessId().unwrap_or(0);
                if pid == 0 || pid == std::process::id() {
                    continue;
                }
                let Ok(volume) = session.cast::<ISimpleAudioVolume>() else { continue };
                let name = match details.GetSessionIdentifier() {
                    Ok(text) => {
                        let name = text.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(text.0 as *const core::ffi::c_void));
                        name
                    }
                    Err(_) => String::new(),
                };
                let active = session.GetState().is_ok_and(|state| state == AudioSessionStateActive);
                let peak = if active { session.cast::<IAudioMeterInformation>().and_then(|meter| meter.GetPeakValue()).unwrap_or(0.0) } else { 0.0 };
                found.push(Playing { pid, name, volume, peak });
            }
        }
        found
    }

    /// Whoever plays loudest right now; None while nothing plays.
    unsafe fn loudest() -> Option<Playing> {
        // SAFETY: see `apps`.
        unsafe { apps() }.into_iter().filter(|app| app.peak > 0.001).max_by(|a, b| a.peak.total_cmp(&b.peak))
    }

    fn change_notes<R: Runtime>(app: &AppHandle<R>, change: impl FnOnce(&mut BTreeMap<String, f32>)) {
        let _ = app.state::<crate::storage::Database>().with(|conn| {
            let before = crate::storage::kv_get(conn, NOTE)?.unwrap_or_default();
            let mut notes = notes_from(&before);
            change(&mut notes);
            let after = if notes.is_empty() { String::new() } else { serde_json::to_string(&notes).unwrap_or_default() };
            if after == before { Ok(()) } else { crate::storage::kv_set(conn, NOTE, &after) }
        });
    }

    /// An app NOVA turned down; it gets its own volume back when this goes, however that happens.
    struct TurnedDown<R: Runtime> {
        app: AppHandle<R>,
        name: String,
        volume: ISimpleAudioVolume,
        was: f32,
    }

    impl<R: Runtime> TurnedDown<R> {
        unsafe fn new(app: &AppHandle<R>, playing: &Playing) -> windows::core::Result<Self> {
            // SAFETY: COM calls on an object owned by `playing`.
            unsafe {
                let was = playing.volume.GetMasterVolume()?;
                // Written down first: if NOVA is killed right now, its next start can still give it back.
                change_notes(app, |notes| {
                    notes.insert(playing.name.clone(), was);
                });
                playing.volume.SetMasterVolume(TURNED_DOWN, std::ptr::null())?;
                Ok(TurnedDown { app: app.clone(), name: playing.name.clone(), volume: playing.volume.clone(), was })
            }
        }
    }

    impl<R: Runtime> Drop for TurnedDown<R> {
        fn drop(&mut self) {
            // SAFETY: COM call on an object owned here.
            if unsafe { self.volume.SetMasterVolume(self.was, std::ptr::null()) }.is_ok() {
                change_notes(&self.app, |notes| {
                    notes.remove(&self.name);
                });
            }
        }
    }

    /// Gives every app its volume back that NOVA turned down and never turned up again (it was
    /// killed in between). Until such an app plays again there is nothing to turn up, and its
    /// note stays.
    pub fn recover<R: Runtime>(app: &AppHandle<R>) {
        let raw = app.state::<crate::storage::Database>().with(|conn| crate::storage::kv_get(conn, NOTE)).ok().flatten().unwrap_or_default();
        let notes = notes_from(&raw);
        if notes.is_empty() {
            return;
        }
        // SAFETY: COM calls on objects owned here.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut given_back = Vec::new();
            for playing in apps() {
                let Some(was) = notes.get(&playing.name) else { continue };
                if playing.volume.SetMasterVolume(was.clamp(0.0, 1.0), std::ptr::null()).is_ok() {
                    given_back.push(playing.name);
                }
            }
            change_notes(app, |notes| notes.retain(|name, _| !given_back.contains(name)));
        }
    }

    struct Event(HANDLE);

    impl Drop for Event {
        fn drop(&mut self) {
            // SAFETY: the handle is ours and closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// One app, from the moment it is the loudest until it falls silent or NOVA is told to stop.
    unsafe fn session<R: Runtime>(app: &AppHandle<R>, stop: &AtomicBool) -> windows::core::Result<()> {
        // SAFETY: see `run`.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            recover(app);
            // Nothing plays: the page lets the edges breathe by itself, and NOVA looks again soon.
            let Some(playing) = loudest() else { return Ok(()) };
            let news = Event(CreateEventW(None, false, false, PCWSTR::null())?);
            let listener = sound_of(playing.pid)?;
            listener.SetEventHandle(news.0)?;
            let reader: IAudioCaptureClient = listener.GetService()?;
            let (player, writer, holds) = speakers()?;
            listener.Start()?;
            player.Start()?;
            // Ended while this was being set up (NOVA itself perhaps): nothing is changed anymore.
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            // From here on NOVA plays this app's sound; the app itself is turned down until this goes.
            let quiet = TurnedDown::new(app, &playing)?;
            // What NOVA hears is the app turned down: this brings it back to how loud the app was.
            let loudness = quiet.was / TURNED_DOWN;
            let settled = Instant::now() + SETTLE;

            let mut boost = [BassBoost::new(), BassBoost::new()];
            let mut spectrum = Spectrum::new();
            let mut beat = Beat::default();
            let mut waiting: Vec<f32> = Vec::new();
            let (mut energy, mut counted) = (0.0f32, 0usize);
            let mut last_frame = Instant::now();
            let mut last_heard = Instant::now();

            let result = (|| -> windows::core::Result<()> {
                while !stop.load(Ordering::Relaxed) && last_heard.elapsed() < LET_GO {
                    let _ = WaitForSingleObject(news.0, 10);
                    while reader.GetNextPacketSize()? > 0 {
                        let mut data = std::ptr::null_mut();
                        let (mut frames, mut flags) = (0u32, 0u32);
                        reader.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                        let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                        let samples: &[f32] = if silent { &[] } else { std::slice::from_raw_parts(data.cast(), frames as usize * 2) };
                        // Not yet turned down, or turned up again by someone else: this piece stays unplayed.
                        let loudest = samples.iter().fold(0.0f32, |most, sample| most.max(sample.abs())) * loudness;
                        let usable = !silent && Instant::now() >= settled && loudest <= TOO_LOUD;
                        for frame in 0..frames as usize {
                            let (left, right) = if usable { (samples[frame * 2] * loudness, samples[frame * 2 + 1] * loudness) } else { (0.0, 0.0) };
                            if left.abs() > 1e-4 || right.abs() > 1e-4 {
                                last_heard = Instant::now();
                            }
                            spectrum.push((left + right) * 0.5);
                            let ((out_left, low_left), (out_right, low_right)) = (boost[0].run(left), boost[1].run(right));
                            energy += ((low_left + low_right) * 0.5).powi(2);
                            waiting.extend([out_left, out_right]);
                        }
                        counted += frames as usize;
                        reader.ReleaseBuffer(frames)?;
                    }

                    let mut queued = player.GetCurrentPadding()?;
                    if queued == 0 && !waiting.is_empty() {
                        // Starting from nothing: a little silence first, so the next pieces arrive in time.
                        let room = writer.GetBuffer(CUSHION)?;
                        std::ptr::write_bytes(room, 0, CUSHION as usize * 8);
                        writer.ReleaseBuffer(CUSHION, 0)?;
                        queued = CUSHION;
                    }
                    let fits = ((holds - queued) as usize).min(waiting.len() / 2);
                    if fits > 0 {
                        let room = writer.GetBuffer(fits as u32)?;
                        std::ptr::copy_nonoverlapping(waiting.as_ptr(), room.cast::<f32>(), fits * 2);
                        writer.ReleaseBuffer(fits as u32, 0)?;
                        waiting.drain(..fits * 2);
                    }
                    // Fell behind: rather a gap than sound that trails more and more.
                    if waiting.len() / 2 > MOST_WAITING {
                        waiting.clear();
                    }

                    let now = Instant::now();
                    if now.duration_since(last_frame) >= FRAME_EVERY {
                        if counted == 0 {
                            // The app is silent: Windows sends nothing at all then.
                            spectrum.push_silence((now.duration_since(last_frame).as_secs_f32() * RATE) as usize);
                        }
                        let lows_now = if counted > 0 { energy / counted as f32 } else { 0.0 };
                        let frame = Frame { bands: spectrum.bars(), bass: bass_level(lows_now), beat: beat.hit(lows_now, now) };
                        let _ = app.emit_to(LABEL, EVENT_FRAME, frame);
                        (energy, counted, last_frame) = (0.0, 0, now);
                    }
                }
                Ok(())
            })();

            // NOVA stops listening before the app gets its own volume back, so the app's full
            // volume is never made up for; what NOVA still has queued plays out over the handover.
            let _ = listener.Stop();
            drop(quiet);
            std::thread::sleep(Duration::from_millis(30));
            let _ = player.Stop();
            result
        }
    }

    /// What this PC does, measured on whatever plays right now (nothing may be muted for it):
    /// is an app's sound handed out as it was before the app's own volume, or after? For a
    /// moment the app is turned down and up again. Run by hand:
    /// cargo test --offline --lib pulse -- --ignored --nocapture
    #[cfg(test)]
    #[test]
    #[ignore]
    fn this_pc_hands_out_an_apps_sound_before_or_after_its_volume() {
        // SAFETY: as in `session`; nothing is written to the speakers.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let all = apps();
            for app in &all {
                eprintln!("PULSE app pid {} peak {:.3} volume {:.2} name …{}", app.pid, app.peak, app.volume.GetMasterVolume().unwrap_or(-1.0), app.name.chars().rev().take(48).collect::<String>().chars().rev().collect::<String>());
            }
            let Some(playing) = loudest() else {
                eprintln!("PULSE nothing plays: start a song and run this again");
                return;
            };
            let news = Event(CreateEventW(None, false, false, PCWSTR::null()).unwrap());
            let listener = sound_of(playing.pid).expect("the app's sound");
            listener.SetEventHandle(news.0).unwrap();
            let reader: IAudioCaptureClient = listener.GetService().unwrap();
            listener.Start().unwrap();
            let loudness = |milliseconds: u64| {
                let began = Instant::now();
                let (mut sum, mut count) = (0.0f64, 0u64);
                while began.elapsed() < Duration::from_millis(milliseconds) {
                    let _ = WaitForSingleObject(news.0, 10);
                    while reader.GetNextPacketSize().unwrap() > 0 {
                        let mut data = std::ptr::null_mut();
                        let (mut frames, mut flags) = (0u32, 0u32);
                        reader.GetBuffer(&mut data, &mut frames, &mut flags, None, None).unwrap();
                        if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !data.is_null() {
                            sum += std::slice::from_raw_parts(data.cast::<f32>(), frames as usize * 2).iter().map(|sample| f64::from(*sample).powi(2)).sum::<f64>();
                        }
                        count += u64::from(frames) * 2;
                        reader.ReleaseBuffer(frames).unwrap();
                    }
                }
                if count == 0 { 0.0 } else { (sum / count as f64).sqrt() }
            };
            let was = playing.volume.GetMasterVolume().unwrap();
            let before = loudness(350);
            playing.volume.SetMasterVolume(was * 0.1, std::ptr::null()).unwrap();
            let _ = loudness(120);
            let turned_down = loudness(350);
            playing.volume.SetMasterVolume(0.0, std::ptr::null()).unwrap();
            let _ = loudness(120);
            let at_zero = loudness(350);
            playing.volume.SetMasterVolume(was, std::ptr::null()).unwrap();
            let _ = loudness(120);
            let after = loudness(350);
            listener.Stop().unwrap();
            eprintln!("PULSE pid {} volume {was:.2}: loudness before {before:.4}, at a tenth {turned_down:.4}, at zero {at_zero:.4}, back {after:.4}", playing.pid);
            assert!((playing.volume.GetMasterVolume().unwrap() - was).abs() < 0.001, "the volume is back where it was");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hertz: f32, loudness: f32) -> impl Iterator<Item = f32> {
        (0..).map(move |i| loudness * (2.0 * std::f32::consts::PI * hertz * i as f32 / RATE).sin())
    }

    #[test]
    fn four_quick_taps_do_it_and_slow_ones_dont() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut taps = Taps::default();
        assert_eq!([taps.press(at(0)), taps.press(at(150)), taps.press(at(300)), taps.press(at(450))], [false, false, false, true]);
        // The run starts over: a fifth tap right after is the first of a new one.
        assert!(!taps.press(at(600)));
        assert_eq!([taps.press(at(700)), taps.press(at(800)), taps.press(at(900))], [false, false, true]);
        // Too far apart: never.
        let mut slow = Taps::default();
        assert!((0..12).all(|i| !slow.press(at(10_000 + i * 500))));
        // A pause in the middle forgets the taps before it.
        let mut paused = Taps::default();
        assert_eq!([paused.press(at(0)), paused.press(at(100)), paused.press(at(200)), paused.press(at(2000)), paused.press(at(2100))], [false; 5]);
    }

    #[test]
    fn the_fft_finds_a_tone_where_it_is() {
        let n = 1024;
        let mut re: Vec<f32> = (0..n).map(|i| (2.0 * std::f32::consts::PI * 64.0 * i as f32 / n as f32).cos()).collect();
        let mut im = vec![0.0; n];
        fft(&mut re, &mut im);
        let size = |bin: usize| re[bin].hypot(im[bin]);
        assert!((size(64) - n as f32 / 2.0).abs() < 1.0, "{}", size(64));
        assert!((0..n / 2).filter(|bin| *bin != 64).all(|bin| size(bin) < 1.0));
    }

    #[test]
    fn low_tones_light_the_low_bars_and_high_tones_the_high_ones() {
        let bars = |hertz: f32| {
            let mut spectrum = Spectrum::new();
            sine(hertz, 0.5).take(FFT_SIZE).for_each(|sample| spectrum.push(sample));
            spectrum.bars()
        };
        let loudest = |bars: &[f32]| bars.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(index, _)| index).unwrap();
        let (low, high) = (bars(60.0), bars(8000.0));
        assert_eq!(low.len(), BANDS);
        assert!(loudest(&low) < 6, "{}", loudest(&low));
        assert!(loudest(&high) > 36, "{}", loudest(&high));
        assert!(low[40] < 0.2 && high[2] < 0.2);
        assert!(low.iter().chain(&high).all(|bar| (0.0..=1.0).contains(bar)));
        // Silence is nothing, and sound that stopped falls away.
        let mut quiet = Spectrum::new();
        sine(200.0, 0.5).take(FFT_SIZE).for_each(|sample| quiet.push(sample));
        quiet.push_silence(FFT_SIZE * 4);
        assert!(quiet.bars().iter().all(|bar| *bar == 0.0));
    }

    #[test]
    fn the_boost_lifts_the_lows_of_the_sound_itself_and_stays_inside_full_scale() {
        let through = |hertz: f32| {
            let mut boost = BassBoost::new();
            sine(hertz, 0.1).take(48_000).map(|sample| boost.run(sample).0).skip(24_000).fold(0.0f32, |most, out| most.max(out.abs()))
        };
        // Up high the sound is what it was, less the room made for the bass.
        assert!((through(2000.0) - 0.1 * HEADROOM).abs() < 0.003, "{}", through(2000.0));
        // Down low it is several times that: close to 1 + SHELF.
        let lift = through(40.0) / through(2000.0);
        assert!(lift > 3.5 && lift <= 1.0 + SHELF, "{lift}");
        // The lows it reports for the beat are the lows, not the rest.
        let mut boost = BassBoost::new();
        let lows = sine(3000.0, 0.5).take(48_000).map(|sample| boost.run(sample).1).skip(24_000).fold(0.0f32, |most, low| most.max(low.abs()));
        assert!(lows < 0.002, "{lows}");
        // The limiter: nothing changes below the knee, nothing passes full scale above it.
        assert_eq!(limit(0.5), 0.5);
        assert_eq!(limit(-0.79), -0.79);
        assert!([0.9, 1.0, 3.0, 100.0, -100.0].iter().all(|loud| limit(*loud).abs() <= 1.0 && limit(*loud).abs() > 0.8));
        assert!(limit(0.9) < 0.9);
    }

    #[test]
    fn a_bass_hit_is_a_jump_and_two_need_a_moment_between_them() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut beat = Beat::default();
        // Sound out of silence is a hit; a steady hum after it is none, however long.
        assert!(beat.hit(0.001, at(0)));
        assert!((1..60).all(|i| !beat.hit(0.001, at(i * 16))));
        assert!(beat.hit(0.01, at(1000)));
        // Still loud right after: the same hit, not a new one.
        assert!(!beat.hit(0.02, at(1016)));
        // Quiet again, then the next hit.
        assert!((0..30).all(|i| !beat.hit(0.001, at(1032 + i * 16))));
        assert!(beat.hit(0.02, at(1600)));
        // Almost nothing never counts.
        let mut silent = Beat::default();
        assert!(!silent.hit(0.000_05, at(5000)));
    }

    #[test]
    fn every_app_turned_down_keeps_its_own_note() {
        assert!(notes_from("").is_empty());
        assert!(notes_from("nonsense").is_empty());
        // The one-app note of the first builds still counts.
        assert_eq!(notes_from("0.8|app.exe|{1}"), BTreeMap::from([("app.exe|{1}".to_string(), 0.8)]));
        let two = BTreeMap::from([("a|b".to_string(), 0.5), ("c".to_string(), 1.0)]);
        assert_eq!(notes_from(&serde_json::to_string(&two).unwrap()), two);
    }

    #[test]
    fn the_page_gets_what_was_agreed() {
        let frame = Frame { bands: vec![0.0, 0.5], bass: 0.25, beat: true };
        assert_eq!(serde_json::to_value(&frame).unwrap(), serde_json::json!({ "bands": [0.0, 0.5], "bass": 0.25, "beat": true }));
        assert_eq!(bass_level(0.0), 0.0);
        assert_eq!(bass_level(1.0), 1.0);
        assert!(bass_level(0.01) > 0.4 && bass_level(0.01) < 0.7);
    }

    #[test]
    fn it_is_on_until_someone_switches_it_off() {
        let db = crate::storage::Database::in_memory_for_tests();
        assert!(load_enabled(&db));
        db.with(|conn| crate::storage::kv_set(conn, SETTING, "false")).unwrap();
        assert!(!load_enabled(&db));
        db.with(|conn| crate::storage::kv_set(conn, SETTING, "true")).unwrap();
        assert!(load_enabled(&db));
    }
}
