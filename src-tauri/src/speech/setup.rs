//! Which voice and which recognizer this PC should use, and getting them ready
//! with one call. Nobody has to know models to speak with NOVA once: the island
//! offers exactly what is missing when it can't listen, and a first-run setup
//! can ask here and start everything with `speech_prepare`.
//!
//! Preferences aren't touched: on "auto" the recognizer picks itself (see
//! `stt::listens_offline`), so having it on disk is all it takes.

use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Runtime, WebviewWindow};

use super::{catalog, hardware, lock, state, stt, CommandResult, Install};
use crate::tts::VoiceInstall;

const EVENT_SETUP: &str = "speech://setup";
/// What offline hearing needs, in the order it is loaded.
const HEARING: [&str; 2] = ["runtime", "parakeet"];
/// Who speaks unless the user chose a voice: a natural German one, quick on every PC.
const VOICE: &str = "thorsten";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Hearing {
    Offline,
    Windows,
}

/// What to get ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum What {
    /// The offline recognizer, whatever else there is.
    Hearing,
    /// Everything recommended for this PC.
    All,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Work {
    #[default]
    Idle,
    /// Over all that was asked for, not per file.
    Loading {
        percent: u8,
    },
    Done,
    Failed {
        message: String,
    },
}

/// The recommendation for this PC, and how far along it is.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    /// NOVA can listen right now, one way or the other.
    hears: bool,
    /// The recognizer this PC should use.
    hearing: Hearing,
    /// What is left to download for offline hearing; 0 once it is there.
    hearing_bytes: u64,
    /// The voice this PC should use: the user's own choice, or NOVA's German one.
    voice: String,
    voice_ready: bool,
    voice_bytes: u64,
    work: Work,
    /// A game or a video fills the screen: not the moment to open the microphone unasked.
    covered: bool,
}

/// What is being loaded.
#[derive(Debug, Default)]
struct Run {
    parts: Vec<&'static str>,
    /// How it ended; none while it runs.
    ended: Option<Result<(), String>>,
}

#[derive(Default)]
pub struct SetupState {
    run: Mutex<Option<Run>>,
    /// The last one sent, so the same isn't sent twice.
    sent: Mutex<Option<Setup>>,
}

/// The recognizer for a PC: offline where it keeps up (nothing leaves the PC and it works
/// without internet). A slow PC is better off with Windows, if Windows can listen at all.
fn recommend(keeps_up: bool, windows_listens: bool, hardware: &hardware::Report) -> Hearing {
    let runs = hardware.avx2 && hardware.memory_total >= 4 << 30;
    if keeps_up || (!windows_listens && runs) {
        Hearing::Offline
    } else {
        Hearing::Windows
    }
}

fn part_bytes(id: &str) -> u64 {
    if id == VOICE { crate::tts::BUNDLE_BYTES } else { catalog::item(id).map_or(0, |item| item.size()) }
}

fn part_state<R: Runtime>(app: &AppHandle<R>, id: &str) -> Install {
    if id == VOICE {
        return match crate::tts::status(app) {
            VoiceInstall::Missing => Install::Missing,
            VoiceInstall::Downloading { percent } => Install::Downloading { percent },
            VoiceInstall::Ready => Install::Ready,
            VoiceInstall::Failed { message } => Install::Failed { message: super::download_problem(&message).into() },
        };
    }
    catalog::item(id).map_or(Install::Missing, |item| super::install_state(app, item))
}

/// How much of `parts` (their size and state) is there, 0–99: 100 is for when it all works.
fn percent(parts: &[(u64, Install)]) -> u8 {
    let total: u64 = parts.iter().map(|(bytes, _)| bytes).sum::<u64>().max(1);
    let done: u64 = parts
        .iter()
        .map(|(bytes, install)| match install {
            Install::Ready => *bytes,
            Install::Downloading { percent } => bytes * u64::from(*percent) / 100,
            _ => 0,
        })
        .sum();
    (done * 100 / total).min(99) as u8
}

fn work<R: Runtime>(app: &AppHandle<R>) -> Work {
    let parts = {
        let run = lock(&state(app).setup.run);
        match run.as_ref() {
            None => return Work::Idle,
            Some(Run { ended: Some(Ok(())), .. }) => return Work::Done,
            Some(Run { ended: Some(Err(message)), .. }) => return Work::Failed { message: message.clone() },
            Some(run) => run.parts.clone(),
        }
    };
    Work::Loading { percent: percent(&parts.into_iter().map(|id| (part_bytes(id), part_state(app, id))).collect::<Vec<_>>()) }
}

/// What is left to download for offline hearing.
pub fn hearing_bytes<R: Runtime>(app: &AppHandle<R>) -> u64 {
    HEARING.into_iter().filter_map(catalog::item).filter(|item| !super::installed(app, item)).map(|item| item.size()).sum()
}

/// How far the offline hearing is, 0–99, while it is being downloaded, whoever asked for it.
pub fn hearing_loads<R: Runtime>(app: &AppHandle<R>) -> Option<u8> {
    let parts = HEARING.map(|id| (part_bytes(id), part_state(app, id)));
    parts.iter().any(|(_, state)| matches!(state, Install::Downloading { .. })).then(|| percent(&parts))
}

/// What this PC should use, and how far along it is.
pub fn setup<R: Runtime>(app: &AppHandle<R>) -> Setup {
    let hearing_bytes = hearing_bytes(app);
    let windows_listens = stt::windows_listens(app);
    let hardware = super::hardware(app);
    let chosen = crate::agent::prefs(app).voice;
    let own = chosen.is_empty() || chosen == format!("nova:{VOICE}");
    let voice_bytes = if !own || crate::tts::bundled_voice(app).is_some() { 0 } else { part_bytes(VOICE) };
    Setup {
        hears: hearing_bytes == 0 || windows_listens,
        hearing: recommend(stt::keeps_up(stt::measured(app), hardware), windows_listens, hardware),
        hearing_bytes,
        voice: if chosen.is_empty() { format!("nova:{VOICE}") } else { chosen },
        voice_ready: voice_bytes == 0,
        voice_bytes,
        work: work(app),
        covered: crate::assistant::fullscreen_in_front(),
    }
}

/// Tells NOVA's pages, if anything changed.
pub fn publish<R: Runtime>(app: &AppHandle<R>) {
    let now = setup(app);
    {
        let mut sent = lock(&state(app).setup.sent);
        if sent.as_ref() == Some(&now) {
            return;
        }
        *sent = Some(now.clone());
    }
    let _ = app.emit(EVENT_SETUP, now);
}

/// The parts of `what` that aren't here yet. `offline`: the recommended recognizer is the offline one.
fn parts(what: What, offline: bool, hearing_bytes: u64, voice_bytes: u64) -> Vec<&'static str> {
    let mut parts = Vec::new();
    if hearing_bytes > 0 && (what == What::Hearing || offline) {
        parts.extend(HEARING);
    }
    if voice_bytes > 0 && what == What::All {
        parts.push(VOICE);
    }
    parts
}

impl Run {
    /// Adds what is asked for while a run is under way (true), or starts one (false).
    fn join(run: &mut Option<Run>, wanted: Vec<&'static str>) -> bool {
        if let Some(Run { parts, ended: None }) = run {
            for part in wanted {
                if !parts.contains(&part) {
                    parts.push(part);
                }
            }
            return true;
        }
        *run = Some(Run { parts: wanted, ended: None });
        false
    }
}

/// Gets `what` ready in the background; asked again while it loads, it goes on with the same run.
pub fn prepare<R: Runtime>(app: &AppHandle<R>, what: What) {
    let now = setup(app);
    let wanted = parts(what, now.hearing == Hearing::Offline, now.hearing_bytes, now.voice_bytes);
    if Run::join(&mut lock(&state(app).setup.run), wanted) {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let outcome = load(&handle).await;
        {
            let mut run = lock(&state(&handle).setup.run);
            // Called off meanwhile: there is no run any more to end.
            let Some(run) = run.as_mut() else { return };
            run.ended = Some(outcome.clone());
        }
        if outcome.is_ok() {
            stt::warm(&handle);
        }
        publish(&handle);
    });
}

/// Loads the parts of the run one after the other.
async fn load<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let mut at = 0;
    loop {
        let Some(part) = lock(&state(app).setup.run).as_ref().and_then(|run| run.parts.get(at).copied()) else { return Ok(()) };
        if !matches!(part_state(app, part), Install::Ready) {
            if part == VOICE {
                crate::tts::tts_install(app.clone()).await?;
            } else if let Some(item) = catalog::item(part) {
                super::begin_install(app, item);
            }
            loop {
                publish(app);
                tokio::time::sleep(Duration::from_millis(250)).await;
                match part_state(app, part) {
                    Install::Downloading { .. } => {}
                    Install::Ready => break,
                    Install::Failed { message } => return Err(message),
                    // Called off.
                    Install::Missing => return Err("Der Download wurde abgebrochen.".into()),
                }
            }
        }
        at += 1;
    }
}

/// Calls off what `prepare` is loading. What has arrived stays and is used the next time.
pub fn cancel<R: Runtime>(app: &AppHandle<R>) {
    let Some(run) = lock(&state(app).setup.run).take() else { return };
    if run.ended.is_none() {
        // NOVA's voice is small and may be in use elsewhere; it just finishes.
        for item in run.parts.into_iter().filter(|part| *part != VOICE).filter_map(catalog::item) {
            super::cancel_install(app, item);
        }
    }
    super::publish(app);
}

/// Only NOVA's own window and its engine page ask for this.
fn allowed(window: &str) -> CommandResult<()> {
    if window == "main" || window == crate::assistant::PANEL_LABEL { Ok(()) } else { Err("Das geht nur in NOVAs Fenster".into()) }
}

/// What voice and recognition this PC should use, and how far along it is.
#[tauri::command]
pub async fn speech_setup<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<Setup> {
    allowed(window.label())?;
    tauri::async_runtime::spawn_blocking(move || setup(&app)).await.map_err(|e| e.to_string())
}

/// Gets it ready: "hearing" (NOVA's offline recognizer) or "all" that is recommended here.
#[tauri::command]
pub async fn speech_prepare<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, what: What) -> CommandResult<Setup> {
    allowed(window.label())?;
    tauri::async_runtime::spawn_blocking(move || {
        prepare(&app, what);
        setup(&app)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn speech_prepare_cancel<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<Setup> {
    allowed(window.label())?;
    tauri::async_runtime::spawn_blocking(move || {
        cancel(&app);
        setup(&app)
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(avx2: bool, gigabytes: u64) -> hardware::Report {
        hardware::Report {
            cpu: "CPU".into(),
            physical_cores: 4,
            logical_cores: 8,
            avx2,
            avx512: false,
            memory_total: gigabytes << 30,
            memory_available: 2 << 30,
            adapters: Vec::new(),
            cuda: false,
            rocm: false,
            vulkan: false,
        }
    }

    #[test]
    fn recommends_what_works_best_on_the_pc() {
        assert_eq!(recommend(true, true, &pc(true, 16)), Hearing::Offline);
        assert_eq!(recommend(false, true, &pc(true, 8)), Hearing::Windows, "slow, and Windows listens");
        assert_eq!(recommend(false, false, &pc(true, 8)), Hearing::Offline, "slow words beat none");
        assert_eq!(recommend(false, false, &pc(false, 8)), Hearing::Windows, "the model doesn't run there");
    }

    #[test]
    fn loads_only_what_is_missing() {
        assert_eq!(parts(What::Hearing, false, 700, 80), HEARING);
        assert_eq!(parts(What::Hearing, true, 0, 80), Vec::<&str>::new());
        assert_eq!(parts(What::All, true, 700, 80), ["runtime", "parakeet", "thorsten"]);
        assert_eq!(parts(What::All, false, 700, 80), ["thorsten"], "Windows listens here: no 700 MB for nothing");
        assert_eq!(parts(What::All, true, 0, 0), Vec::<&str>::new());
    }

    #[test]
    fn one_bar_for_all_downloads() {
        let parts = |runtime: Install, model: Install| [(36, runtime), (673, model)];
        assert_eq!(percent(&parts(Install::Downloading { percent: 0 }, Install::Missing)), 0);
        assert_eq!(percent(&parts(Install::Ready, Install::Downloading { percent: 50 })), 52);
        // Never "100 %" while something is still to be done.
        assert_eq!(percent(&parts(Install::Ready, Install::Ready)), 99);
        assert_eq!(percent(&[]), 0);
    }

    #[test]
    fn a_second_request_joins_the_one_under_way() {
        let mut run = None;
        assert!(!Run::join(&mut run, HEARING.to_vec()));
        assert!(Run::join(&mut run, vec!["parakeet", VOICE]), "no second start");
        assert_eq!(run.as_ref().unwrap().parts, ["runtime", "parakeet", "thorsten"]);
        run.as_mut().unwrap().ended = Some(Err("weg".into()));
        assert!(!Run::join(&mut run, vec![VOICE]), "after a failure it starts afresh");
        assert!(run.unwrap().ended.is_none());
    }

    #[test]
    fn serializes_for_the_pages() {
        let setup = Setup {
            hears: false,
            hearing: Hearing::Offline,
            hearing_bytes: 708_740_696,
            voice: "nova:thorsten".into(),
            voice_ready: true,
            voice_bytes: 0,
            work: Work::Loading { percent: 42 },
            covered: false,
        };
        assert_eq!(
            serde_json::to_value(setup).unwrap(),
            serde_json::json!({
                "hears": false, "hearing": "offline", "hearingBytes": 708_740_696u64, "voice": "nova:thorsten", "voiceReady": true, "voiceBytes": 0,
                "work": { "state": "loading", "percent": 42 }, "covered": false
            })
        );
        assert!(allowed("main").is_ok() && allowed("assistant").is_ok() && allowed("island").is_err() && allowed("dock").is_err());
    }

    #[test]
    fn the_hearing_is_as_big_as_the_button_says() {
        let bytes: u64 = HEARING.into_iter().map(part_bytes).sum();
        assert!((650..750).contains(&(bytes / 1_000_000)), "{bytes}");
        assert_eq!(part_bytes(VOICE), crate::tts::BUNDLE_BYTES);
    }
}
