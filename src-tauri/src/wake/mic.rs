//! What the wake listener needs from Windows: microphone samples (WASAPI,
//! shared mode), how loud the speakers are, when the keyboard or mouse was
//! last used, and whether the PC is locked.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::core::{Interface, BOOL};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, AudioCategory_Other, AudioClientProperties, IAudioCaptureClient, IAudioClient, IAudioClient2, IMMDevice, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMOPTIONS_RAW, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};

const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
/// How often captured audio is collected.
const POLL: Duration = Duration::from_millis(20);
/// Windows keeps so much for whoever collects late (in 100 ns): a second. With less, a busy PC
/// swallowed words. It delays nothing, as what is there is collected every time.
const BUFFER: i64 = 10_000_000;
/// How often NOVA looks whether another microphone is the default one now.
const LOOK_FOR_ANOTHER: Duration = Duration::from_secs(1);
/// A microphone delivers something all the time, silence too. One that delivers nothing for so
/// long isn't there any more, though Windows hasn't said so (seen with wireless headsets).
const NOTHING_COMES: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MicError {
    /// Windows privacy settings block microphone access.
    Denied,
    /// No microphone is connected or enabled.
    Missing,
    /// The microphone went away (unplugged, disabled, default changed).
    Lost,
    Other(String),
}

impl From<windows::core::Error> for MicError {
    fn from(error: windows::core::Error) -> Self {
        match error.code().0 as u32 {
            0x8007_0005 => MicError::Denied,
            0x8007_0490 | 0x8889_0010 => MicError::Missing,
            0x8889_0004 => MicError::Lost,
            code => MicError::Other(format!("0x{code:08X}")),
        }
    }
}

/// The sample layout of the capture stream.
#[derive(Debug, Clone, Copy)]
struct Layout {
    float: bool,
    bits: u16,
    channels: usize,
    rate: u32,
}

/// Reads the mix format, including the extensible variant (whose sub-format
/// GUID starts with the plain format tag).
///
/// SAFETY: `format` must point to a valid WAVEFORMATEX (or WAVEFORMATEXTENSIBLE
/// when its tag says so), as returned by `IAudioClient::GetMixFormat`.
unsafe fn layout(format: *const WAVEFORMATEX) -> Result<Layout, MicError> {
    let base = std::ptr::read_unaligned(format);
    let tag = if base.wFormatTag == WAVE_FORMAT_EXTENSIBLE {
        let extensible = std::ptr::read_unaligned(format as *const WAVEFORMATEXTENSIBLE);
        extensible.SubFormat.data1 as u16
    } else {
        base.wFormatTag
    };
    let layout = Layout { float: tag == WAVE_FORMAT_IEEE_FLOAT, bits: base.wBitsPerSample, channels: base.nChannels.max(1) as usize, rate: base.nSamplesPerSec };
    match (tag, layout.bits) {
        (WAVE_FORMAT_IEEE_FLOAT, 32) | (WAVE_FORMAT_PCM, 16 | 24 | 32) => Ok(layout),
        _ => Err(MicError::Other(format!("unsupported microphone format ({tag}/{} bit)", layout.bits))),
    }
}

/// Averages the channels of interleaved frames into `out`.
fn to_mono(bytes: &[u8], layout: Layout, out: &mut Vec<f32>) {
    let width = (layout.bits / 8) as usize;
    let frame = width * layout.channels;
    for f in bytes.chunks_exact(frame) {
        let sum: f32 = f
            .chunks_exact(width)
            .map(|c| match (layout.float, layout.bits) {
                (true, _) => f32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                (false, 16) => i16::from_le_bytes([c[0], c[1]]) as f32 / 32_768.0,
                (false, 24) => (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8) as f32 / 8_388_608.0,
                _ => i32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f32 / 2_147_483_648.0,
            })
            .sum();
        out.push(sum / layout.channels as f32);
    }
}

/// Starts recording what `client` stands for, as it comes.
///
/// SAFETY: needs COM on the calling thread and a client that wasn't initialized yet. The mix
/// format is freed once.
unsafe fn start(client: &IAudioClient, flags: u32) -> Result<(IAudioCaptureClient, Layout), MicError> {
    let format = client.GetMixFormat()?;
    let layout = layout(format);
    let initialized = layout.is_ok().then(|| client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER, 0, format, None));
    CoTaskMemFree(Some(format as *const _));
    let layout = layout?;
    initialized.transpose()?;
    let reader: IAudioCaptureClient = client.GetService()?;
    client.Start()?;
    Ok((reader, layout))
}

/// Adds everything that was recorded since the last time to `mono`.
///
/// SAFETY: `layout` is that of the stream `reader` reads. Each buffer is released after it was read.
unsafe fn collect(reader: &IAudioCaptureClient, layout: Layout, mono: &mut Vec<f32>) -> windows::core::Result<()> {
    while reader.GetNextPacketSize()? > 0 {
        let mut data = std::ptr::null_mut();
        let (mut frames, mut flags) = (0u32, 0u32);
        reader.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
        if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
            mono.resize(mono.len() + frames as usize, 0.0);
        } else {
            let bytes = std::slice::from_raw_parts(data, frames as usize * layout.channels * (layout.bits / 8) as usize);
            to_mono(bytes, layout, mono);
        }
        reader.ReleaseBuffer(frames)?;
    }
    Ok(())
}

/// What the PC plays, recorded as it goes to the default loudspeakers. Where that doesn't work it
/// is as if nothing was played.
#[derive(Default)]
pub struct Played {
    stream: Option<Loopback>,
    /// When to look for the loudspeakers (again).
    look: Option<Instant>,
}

struct Loopback {
    client: IAudioClient,
    reader: IAudioCaptureClient,
    layout: Layout,
    device: Option<String>,
}

impl Drop for Loopback {
    fn drop(&mut self) {
        // SAFETY: a plain COM call on a started stream.
        let _ = unsafe { self.client.Stop() };
    }
}

impl Loopback {
    /// SAFETY: needs COM on the calling thread.
    unsafe fn open(device: &IMMDevice) -> Result<Self, MicError> {
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let (reader, layout) = start(&client, AUDCLNT_STREAMFLAGS_LOOPBACK)?;
        Ok(Self { client, reader, layout, device: id(device) })
    }
}

impl Played {
    const LOOK_EVERY: Duration = Duration::from_secs(2);

    /// Adds what was played since the last time (nothing, while nothing plays) and says at which
    /// rate. Needs COM on the calling thread, always the same one.
    pub fn collect(&mut self, sound: &mut Vec<f32>) -> u32 {
        // SAFETY: standard WASAPI calls on objects this owns, on the thread that made them.
        unsafe {
            if self.look.is_none_or(|at| at <= Instant::now()) {
                self.look = Some(Instant::now() + Self::LOOK_EVERY);
                let device = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).and_then(|all| all.GetDefaultAudioEndpoint(eRender, eConsole)).ok();
                // Headphones were plugged in, or a screen with loudspeakers.
                if self.stream.as_ref().map(|stream| &stream.device) != device.as_ref().map(|device| id(device)).as_ref() {
                    self.stream = device.and_then(|device| Loopback::open(&device).ok());
                }
            }
            let Some(stream) = &self.stream else { return 0 };
            let rate = stream.layout.rate;
            if collect(&stream.reader, stream.layout, sound).is_err() {
                self.stream = None;
            }
            rate
        }
    }
}

/// Captures the default microphone until `stop` is set, handing mono samples
/// and the sample rate to `sink` every ~20 ms (also with no samples, so the
/// caller can do its periodic work). Needs COM on the calling thread.
pub fn capture(stop: &AtomicBool, sink: impl FnMut(&[f32], u32)) -> Result<(), MicError> {
    capture_with(stop, true, sink)
}

/// The same with Windows' speech processing, and it goes on with the next microphone when this one
/// goes away or another becomes the default: a headset is put on, a cable pulled. In between
/// the sink gets a second of silence, so what was being said is over, and then nothing.
pub fn capture_following(stop: &AtomicBool, sink: &mut dyn FnMut(&[f32], u32)) -> Result<(), MicError> {
    following(stop, &mut |stop, sink| capture_with(stop, false, sink), sink, REOPENS_WITHIN)
}

/// So long NOVA waits for a microphone to be there again.
const REOPENS_WITHIN: Duration = Duration::from_secs(15);
/// Windows needs a moment after a change; until then the old one may still be the default.
const BEFORE_REOPENING: Duration = Duration::from_millis(300);
/// No try to open one takes so long: the PC was asleep.
const ASLEEP: Duration = Duration::from_secs(10);

/// How long the microphone has been gone, `step` after it was `so_far`. A PC that wakes up counts
/// from there: its microphone is back a moment later, and the night before was no waiting.
fn gone_for(so_far: Duration, step: Duration) -> Duration {
    if step > ASLEEP { Duration::ZERO } else { so_far + step }
}

type Open<'a> = &'a mut dyn FnMut(&AtomicBool, &mut dyn FnMut(&[f32], u32)) -> Result<(), MicError>;

fn following(stop: &AtomicBool, open: Open, sink: &mut dyn FnMut(&[f32], u32), within: Duration) -> Result<(), MicError> {
    let mut heard_at = None;
    // For how long there has been none, and when that was looked at.
    let mut gone: Option<(Duration, Instant)> = None;
    loop {
        let outcome = open(stop, &mut |samples, rate| {
            heard_at = Some(rate);
            if !samples.is_empty() {
                gone = None;
            }
            sink(samples, rate);
        });
        let Err(error) = outcome else { return Ok(()) };
        // One that never opened: whoever asked says what is wrong with it.
        let Some(rate) = heard_at.filter(|_| error != MicError::Denied) else { return Err(error) };
        if gone.is_none() {
            sink(&vec![0.0; rate as usize], rate);
        }
        let so_long = gone.map_or(Duration::ZERO, |(so_far, at)| gone_for(so_far, at.elapsed()));
        if so_long >= within {
            return Err(error);
        }
        gone = Some((so_long, Instant::now()));
        let again = Instant::now() + BEFORE_REOPENING;
        while Instant::now() < again {
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            std::thread::sleep(POLL);
            sink(&[], rate);
        }
    }
}

/// What Windows calls this device, for telling two apart.
///
/// SAFETY: needs COM on the calling thread.
unsafe fn id(device: &IMMDevice) -> Option<String> {
    let name = device.GetId().ok()?;
    let text = name.to_string().ok();
    CoTaskMemFree(Some(name.0 as *const _));
    text
}

/// The same; `raw`: without Windows' noise suppression and gain control
/// (right for claps; speech recognition wants them on).
pub fn capture_with(stop: &AtomicBool, raw: bool, mut sink: impl FnMut(&[f32], u32)) -> Result<(), MicError> {
    // SAFETY: standard WASAPI calls on objects this function owns; the mix
    // format is freed once and buffers are released after each read.
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole)?;
        let opened = id(&device);
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        // Raw audio: noise suppression and automatic gain smear claps.
        if let Some(client2) = raw.then(|| client.cast::<IAudioClient2>().ok()).flatten() {
            let properties = AudioClientProperties {
                cbSize: size_of::<AudioClientProperties>() as u32,
                bIsOffload: BOOL(0),
                eCategory: AudioCategory_Other,
                Options: AUDCLNT_STREAMOPTIONS_RAW,
            };
            let _ = client2.SetClientProperties(&properties);
        }
        let (reader, layout) = start(&client, 0)?;

        let mut mono = Vec::with_capacity(layout.rate as usize / 10);
        let (mut looked, mut came) = (Instant::now(), Instant::now());
        let result = (|| -> Result<(), MicError> {
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(POLL);
                mono.clear();
                collect(&reader, layout, &mut mono)?;
                sink(&mono, layout.rate);
                if !mono.is_empty() {
                    came = Instant::now();
                } else if came.elapsed() >= NOTHING_COMES {
                    return Err(MicError::Lost);
                }
                if looked.elapsed() >= LOOK_FOR_ANOTHER {
                    looked = Instant::now();
                    // None at the moment is no change: this one says itself when it is gone.
                    let default = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole).ok().and_then(|device| id(&device));
                    if default.is_some() && opened.is_some() && default != opened {
                        return Err(MicError::Lost);
                    }
                }
            }
            Ok(())
        })();
        let _ = client.Stop();
        result
    }
}

/// Whether Windows has a microphone to record with at all (only a clear "no" counts as none).
pub fn microphone_there() -> bool {
    // SAFETY: standard COM activation on a thread with COM initialized.
    unsafe {
        let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return true };
        !enumerator.GetDefaultAudioEndpoint(eCapture, eConsole).is_err_and(|error| MicError::from(error) == MicError::Missing)
    }
}

/// The default microphone's name in Windows, e.g. "Microphone (USB Audio Device)".
pub fn microphone_name() -> Option<String> {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::System::Com::STGM_READ;
    // SAFETY: standard COM calls on a thread with COM initialized; everything is owned here.
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole).ok()?;
        let name = device.OpenPropertyStore(STGM_READ).ok()?.GetValue(&PKEY_Device_FriendlyName).ok()?.to_string();
        (!name.is_empty()).then_some(name)
    }
}

/// Where sound goes right now: the default output's name in Windows, and whether it is
/// worn (headphones or a headset, also over Bluetooth). Needs COM on the calling thread.
pub fn output_device() -> Option<(String, bool)> {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::PKEY_AudioEndpoint_FormFactor;
    use windows::Win32::System::Com::STGM_READ;
    /// EndpointFormFactor: Headphones and Headset.
    const WORN: [u32; 2] = [3, 5];
    // SAFETY: standard COM calls on a thread with COM initialized; everything is owned here.
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let name = store.GetValue(&PKEY_Device_FriendlyName).ok()?.to_string();
        let form = store.GetValue(&PKEY_AudioEndpoint_FormFactor).ok().and_then(|value| u32::try_from(&value).ok());
        Some((name, form.is_some_and(|form| WORN.contains(&form))))
    }
}

/// How loud the speakers are right now: the output peak scaled by the
/// master volume (0 when muted).
pub struct Speakers {
    meter: IAudioMeterInformation,
    volume: IAudioEndpointVolume,
}

impl Speakers {
    pub fn open() -> Option<Self> {
        // SAFETY: standard COM activation on a thread with COM initialized.
        unsafe {
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            Some(Self { meter: device.Activate(CLSCTX_ALL, None).ok()?, volume: device.Activate(CLSCTX_ALL, None).ok()? })
        }
    }

    /// 0–1, or None once the device is gone.
    pub fn loudness(&self) -> Option<f32> {
        // SAFETY: plain COM getters.
        unsafe {
            let peak = self.meter.GetPeakValue().ok()?;
            let muted = self.volume.GetMute().ok()?.as_bool();
            let level = self.volume.GetMasterVolumeLevelScalar().ok()?;
            Some(if muted { 0.0 } else { (peak * level).clamp(0.0, 1.0) })
        }
    }
}

/// Milliseconds since the last keyboard, mouse or touch input anywhere.
pub fn input_idle_ms() -> u32 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: `info` is a properly sized LASTINPUTINFO.
    if unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        unsafe { GetTickCount() }.wrapping_sub(info.dwTime)
    } else {
        u32::MAX
    }
}

/// The lock screen (or a secure desktop such as a UAC prompt) is showing.
pub fn session_locked() -> bool {
    use windows::Win32::System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP};
    // SAFETY: the handle is closed right away; failure means another desktop has the input.
    match unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) } {
        Ok(desktop) => {
            let _ = unsafe { CloseDesktop(desktop) };
            false
        }
        Err(_) => true,
    }
}

#[link(name = "wtsapi32", kind = "raw-dylib")]
unsafe extern "system" {
    fn WTSQuerySessionInformationW(server: *mut core::ffi::c_void, session: u32, class: i32, buffer: *mut *mut u32, bytes: *mut u32) -> i32;
    fn WTSFreeMemory(memory: *mut core::ffi::c_void);
}

/// The PC is locked, or another account is in front. Unlike `session_locked` not while Windows
/// asks for an administrator: whoever has to answer that is there.
pub fn pc_locked() -> bool {
    session_locked() && lock_flag() != Some(false)
}

/// Whether Windows says of this session that it is locked or behind another one. None: it doesn't say.
fn lock_flag() -> Option<bool> {
    /// WTS_CURRENT_SESSION and WTSSessionInfoEx.
    const SESSION: u32 = u32::MAX;
    const INFO: i32 = 25;
    let (mut info, mut bytes) = (std::ptr::null_mut::<u32>(), 0u32);
    // SAFETY: Windows allocates a WTSINFOEXW and says how big it is; it is only read as far as that
    // and freed once. In it stand the level (1), then from 8 bytes on, because of the 64-bit times
    // behind them: session, state (0 active), flags (0 locked, 1 unlocked, all ones unknown).
    unsafe {
        if WTSQuerySessionInformationW(std::ptr::null_mut(), SESSION, INFO, &mut info, &mut bytes) == 0 || info.is_null() {
            return None;
        }
        let said = (bytes >= 20 && info.read_unaligned() == 1).then(|| (info.add(3).read_unaligned(), info.add(4).read_unaligned()));
        WTSFreeMemory(info.cast());
        match said? {
            (1.., _) | (_, 0) => Some(true),
            (_, 1) => Some(false),
            _ => None,
        }
    }
}

/// Whether "Online speech recognition" is on, which dictation needs.
pub fn dictation_allowed() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the output buffer is a u32 and its size is passed.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Speech_OneCore\\Settings\\OnlineSpeechPrivacy"),
            w!("HasAccepted"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    result.is_ok() && value == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the default microphone delivers, per second (levels only, nothing is
    /// kept), by hand: `cargo test --lib -- --ignored mic_levels --nocapture`.
    #[test]
    #[ignore]
    fn mic_levels() {
        for raw in [false, true] {
            let stop = AtomicBool::new(false);
            let started = std::time::Instant::now();
            let (mut peak, mut energy, mut count, mut second, mut rate_seen) = (0f32, 0f64, 0u64, 0u64, 0);
            crate::shell::with_com(false, || {
                capture_with(&stop, raw, |samples, rate| {
                    rate_seen = rate;
                    for s in samples {
                        peak = peak.max(s.abs());
                        energy += (*s as f64) * (*s as f64);
                    }
                    count += samples.len() as u64;
                    if started.elapsed().as_secs() > second {
                        println!("raw={raw} {rate_seen} Hz s{second}: peak {peak:.3} rms {:.4}", (energy / count.max(1) as f64).sqrt());
                        (peak, energy, count) = (0.0, 0.0, 0);
                        second += 1;
                    }
                    if second >= 6 {
                        stop.store(true, Ordering::Relaxed);
                    }
                })
                .map_err(|e| format!("{e:?}"))
            })
            .unwrap();
        }
    }

    /// Plays microphones one after the other: how many chunks each delivers at which rate, and what
    /// ends it. What the sink got: rate and samples of each call that had some.
    fn follow(microphones: &[(usize, u32, MicError)], within: Duration) -> (Result<(), MicError>, Vec<(u32, usize)>) {
        let stop = AtomicBool::new(false);
        let mut next = microphones.iter();
        let mut got = Vec::new();
        let outcome = following(
            &stop,
            &mut |stop, sink| {
                let Some((chunks, rate, end)) = next.next() else {
                    stop.store(true, Ordering::SeqCst);
                    return Ok(());
                };
                for _ in 0..*chunks {
                    sink(&[0.5; 10], *rate);
                }
                Err(end.clone())
            },
            &mut |samples, rate| {
                if !samples.is_empty() {
                    got.push((rate, samples.len()));
                }
            },
            within,
        );
        (outcome, got)
    }

    #[test]
    fn listening_goes_on_with_the_next_microphone() {
        // A headset is put on: a second of silence ends what was being said, then it goes on.
        let (outcome, got) = follow(&[(2, 48_000, MicError::Lost), (1, 16_000, MicError::Lost)], REOPENS_WITHIN);
        assert_eq!((outcome, got), (Ok(()), vec![(48_000, 10), (48_000, 10), (48_000, 48_000), (16_000, 10), (16_000, 16_000)]));
        // Unplugged, and for a moment there is none at all: silence only once.
        let (outcome, got) = follow(&[(1, 48_000, MicError::Lost), (0, 0, MicError::Missing), (1, 48_000, MicError::Lost)], REOPENS_WITHIN);
        assert_eq!((outcome, got.len()), (Ok(()), 4));
    }

    #[test]
    fn a_microphone_that_stays_away_is_reported() {
        let (outcome, _) = follow(&[(1, 48_000, MicError::Lost), (0, 0, MicError::Missing), (0, 0, MicError::Missing), (0, 0, MicError::Missing)], Duration::from_millis(400));
        assert_eq!(outcome, Err(MicError::Missing));
        // None from the beginning, or not allowed any more: at once.
        assert_eq!(follow(&[(0, 0, MicError::Missing)], REOPENS_WITHIN), (Err(MicError::Missing), vec![]));
        assert_eq!(follow(&[(1, 48_000, MicError::Denied)], REOPENS_WITHIN).0, Err(MicError::Denied));
    }

    #[test]
    fn a_night_asleep_is_no_time_without_a_microphone() {
        let second = Duration::from_secs(1);
        assert_eq!(gone_for(second * 3, Duration::from_millis(400)), Duration::from_millis(3_400));
        assert!(gone_for(second * 14, second * 2) >= REOPENS_WITHIN);
        // The lid was closed in between: it gets its fifteen seconds after waking up.
        assert_eq!(gone_for(second * 14, second * 3600), Duration::ZERO);
    }

    #[test]
    fn a_locked_pc_is_one_whose_desktop_takes_no_input() {
        // What Windows says about the lock is read from its memory: here also on the PC the tests run on.
        let said = lock_flag();
        assert_eq!(pc_locked(), session_locked() && said != Some(false), "{said:?}");
    }

    #[test]
    fn mixes_channels_down() {
        let stereo_float = Layout { float: true, bits: 32, channels: 2, rate: 48_000 };
        let bytes: Vec<u8> = [0.5f32, -0.5, 1.0, 0.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        let mut out = Vec::new();
        to_mono(&bytes, stereo_float, &mut out);
        assert_eq!(out, vec![0.0, 0.5]);

        let mono16 = Layout { float: false, bits: 16, channels: 1, rate: 16_000 };
        out.clear();
        to_mono(&[0x00, 0x40, 0x00, 0xC0], mono16, &mut out);
        assert_eq!(out, vec![0.5, -0.5]);

        let mono24 = Layout { float: false, bits: 24, channels: 1, rate: 44_100 };
        out.clear();
        to_mono(&[0x00, 0x00, 0x40], mono24, &mut out);
        assert_eq!(out, vec![0.5]);
    }
}
