//! What a task from the phone may do. Checked on the PC for every tool call, after
//! `tools::prepare` validated the arguments; the phone's own view is only a display.
//!
//! SECURITY: the match below has no catch-all arm on purpose. A new tool action
//! doesn't compile until someone decides its tier here.

use serde::{Deserialize, Serialize};

use super::protocol::Tier;
use crate::agent::tools::Action;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AllowedKind {
    App,
    Game,
}

/// An app or game the user lets the phone start without a fingerprint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AllowedApp {
    pub kind: AllowedKind,
    /// The app catalog id, or the launcher link of a game.
    pub id: String,
    pub name: String,
}

fn allowed(list: &[AllowedApp], kind: AllowedKind, id: &str) -> bool {
    list.iter().any(|entry| entry.kind == kind && entry.id == id)
}

/// Why something is never done from the phone, for the card and for the model to pass on.
pub const NEVER_FROM_PHONE: &str = "Das geht nur direkt am PC, nicht vom Handy aus.";

pub fn tier(action: &Action, allowlist: &[AllowedApp]) -> Tier {
    use Action::*;
    match action {
        // Questions, status and looking: free.
        Search(_) | List(_) | SystemInfo | LookAtScreen(_) | ListTasks { .. } | NowPlaying | TaskManager | InstalledPrograms | ListWindows | ListGames
        | GameSettings { .. } | FindJunk | ListInstalledGames | ListTimers | Weather(_) | InternetSpeed | YoutubeSearch(_) | YoutubeChannel(_)
        | YoutubeAbout(_) | ListAudioApps | ListOutputs | ListRoutines | ListWatchers | ListMemory(_) | RecallMemory(_) | PcCheck
        | FindDuplicates { .. } | ShowDesktopPlan(_) | StorageUsage(_) | GameTime | RecentLoad | VirusScanStatus
        | ReadWebpage(_) | RelayChannels | ListPronunciations | LookupPronunciation(_) => Tier::Free,
        // Chosen by the user as free (2026-11-08): music controls, timers, websites.
        Media { .. } | SetTimer { .. } | CancelTimers(_) | OpenUrl(_) => Tier::Free,
        // Calling off a shutdown only makes things safer.
        CancelPower | PowerStatus => Tier::Free,
        // NOVA Stream (1.14): a link gives the screen, mouse and keyboard to whoever opens it,
        // so it follows the phone's mode; ending, checking and taking access away are free.
        Stream(crate::stream::Command::Start { .. }) => Tier::Approve,
        Stream(_) => Tier::Free,
        // Decided 2026-12-03 (1.13.4): the phone may do at the PC what the user can, typing and
        // sending in terminals and apps included. SECURITY: a PowerShell command is shown on the
        // phone and needs the fingerprint every time, in every mode (`always_asked`).
        PowerShell { .. } => Tier::Approve,
        // Since 1.13.4 NOVA works mouse, keyboard and games for the phone too (decided
        // 2026-12-03). Looking, moving the pointer and markers without waiting change nothing.
        Mouse { action: crate::control::MouseAction::Move, .. } | ClearMarks => Tier::Free,
        MouseSteps(steps) if steps.iter().all(|step| step.action == crate::control::MouseAction::Move) => Tier::Free,
        GameControl { steps, .. } if steps.is_empty() => Tier::Free,
        Minecraft(crate::control::McTask::Status | crate::control::McTask::FindTrees { .. } | crate::control::McTask::Wait | crate::control::McTask::Stop) => Tier::Free,
        GameControl { .. } | Minecraft(_) => Tier::Approve,
        // Waiting until the user clicks the marked spot needs someone at the PC.
        ShowOnScreen { wait, .. } => {
            if *wait {
                Tier::Never
            } else {
                Tier::Free
            }
        }
        // "Sag Bescheid, wenn …": only a notice. With a routine attached it would act by itself later.
        StartWatching { input, .. } => {
            if input["routine"].is_string() {
                Tier::Never
            } else {
                Tier::Free
            }
        }
        OpenApp { id, .. } => {
            if allowed(allowlist, AllowedKind::App, id) {
                Tier::Free
            } else {
                Tier::Approve
            }
        }
        StartGame(game) => {
            if allowed(allowlist, AllowedKind::Game, &game.link) {
                Tier::Free
            } else {
                Tier::Approve
            }
        }
        // Changes, private reads and typing into other apps: fingerprint on the phone.
        Open(_) | Reveal(_) | CreateDocument { .. } | CreateFolder(_) | Move { .. } | Rename { .. } | Delete(_) | SearchWeb(_) | AddTask { .. }
        | CompleteTask(_) | AddNote { .. } | AddProject(_) | SpotifySearch(_) | EndProcess { .. } | Window { .. } | ReadWindow(_) | SendInput { .. }
        | UseElement { .. } | SpotifyPlay { .. } | SpotifyPlayFromLibrary(_) | SpotifyLibrary | ChangeGameSettings { .. } | RestoreGameSettings(_)
        | VirusScan(_) | CleanUp { .. } | Uninstall { .. } | Power { .. } | ReadClipboard | CopyToClipboard(_) | YoutubePlay(_) | YoutubeKey(_)
        | SetAudioApp { .. } | SetOutput(_) | RunRoutine(_) | StopWatching(_) | Remember(_) | UpdateMemory(_) | Forget(_) | Tidy(_) | UndoTidy | ReadFile { .. }
        | RemoveDuplicates(_) | TidyDesktop(_) | UndoDesktop(_)
        | BrowserRead(_) | SavePronunciation(_) | DeletePronunciation { .. } | Clip { .. } | SendClip(_) | DiscordSend(_) | RelaySend { .. } | RelayAnnounce { .. }
        // Since 1.13.4: clicks, working websites and Spotify's buttons, like at the PC.
        | Mouse { .. } | MouseSteps(_) | Draw(_) | BrowserUse { .. } | SpotifyControl(_)
        // NOVA's own look (2.0): harmless and taken back in a click, but someone may be at the PC.
        | ChangeLook(_) => Tier::Approve,
        // Mail (2.0): reading asks like other private things; drafts stay on the PC. Sending is
        // in `always_asked`, with the whole letter in the question.
        Mail(job) if job.reads() || job.sends() => Tier::Approve,
        Mail(_) => Tier::Free,
        // Never from the phone: lasting automation, which would act by itself later.
        SaveRoutine(_) | DeleteRoutine(_) => Tier::Never,
        // SECURITY: a screenshot for Discord is shown before anyone says yes, and the phone's
        // approval has no picture.
        DiscordShot { .. } => Tier::Never,
        // Opens the PC's microphone for as long as it is on: only somebody at the PC does that.
        StartLive => Tier::Never,
    }
}

/// SECURITY: asked with the fingerprint in every mode, Auto included: a PowerShell command
/// (as at the PC, where it is always shown first) and shutting down or restarting the PC
/// (the phone's settings promise that the chat always asks before those).
pub fn always_asked(action: &Action) -> bool {
    use crate::agent::everyday::Power;
    matches!(action, Action::Mail(job) if job.sends()) || matches!(action, Action::PowerShell { .. } | Action::Power { action: Power::Shutdown | Power::Restart, .. })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;
    use crate::agent::auto::Routine;

    fn app(id: &str) -> Action {
        Action::OpenApp { id: id.into(), name: "Spotify".into() }
    }

    #[test]
    fn apps_are_free_only_on_the_allowlist() {
        let list = vec![AllowedApp { kind: AllowedKind::App, id: "spotify".into(), name: "Spotify".into() }];
        assert_eq!(tier(&app("spotify"), &list), Tier::Free);
        assert_eq!(tier(&app("cmd"), &list), Tier::Approve);
        assert_eq!(tier(&app("spotify"), &[]), Tier::Approve);
        // A game with the same id as an allowed app is not allowed.
        let game = vec![AllowedApp { kind: AllowedKind::Game, id: "spotify".into(), name: "x".into() }];
        assert_eq!(tier(&app("spotify"), &game), Tier::Approve);
    }

    #[test]
    fn questions_are_free_and_changes_need_approval() {
        assert_eq!(tier(&Action::SystemInfo, &[]), Tier::Free);
        assert_eq!(tier(&Action::LookAtScreen(crate::capture::Target::Window), &[]), Tier::Free);
        assert_eq!(tier(&Action::OpenUrl("https://example.com".into()), &[]), Tier::Free);
        assert_eq!(tier(&Action::Delete(PathBuf::from("C:/x")), &[]), Tier::Approve);
        assert_eq!(tier(&Action::EndProcess { name: "steam".into(), pids: vec![1], force: false }, &[]), Tier::Approve);
        assert_eq!(tier(&Action::ReadClipboard, &[]), Tier::Approve);
        assert_eq!(tier(&Action::RecallMemory(Default::default()), &[]), Tier::Free);
        assert_eq!(tier(&Action::UpdateMemory(Default::default()), &[]), Tier::Approve);
        assert_eq!(tier(&Action::StorageUsage("drive-c".into()), &[]), Tier::Free);
        assert_eq!(tier(&Action::RemoveDuplicates(vec!["1-0-1".into()]), &[]), Tier::Approve);
        assert_eq!(tier(&Action::TidyDesktop(vec!["1-0".into()]), &[]), Tier::Approve);
    }

    #[test]
    fn lasting_automation_is_never_from_the_phone() {
        assert_eq!(tier(&Action::SaveRoutine(Routine::default()), &[]), Tier::Never);
        assert_eq!(tier(&Action::StartLive, &[]), Tier::Never);
        assert_eq!(tier(&Action::StartWatching { what: "game_ready".into(), input: json!({ "routine": "Gaming" }) }, &[]), Tier::Never);
        assert_eq!(tier(&Action::StartWatching { what: "game_ready".into(), input: json!({ "game": "Fortnite" }) }, &[]), Tier::Free);
    }

    #[test]
    fn a_picture_nobody_can_see_is_never_approved_on_the_phone() {
        let shot = Action::DiscordShot { id: "a".into(), place: "chat".into(), name: "die Jungs".into(), text: String::new() };
        assert_eq!(tier(&shot, &[]), Tier::Never);
    }

    #[test]
    fn typing_sending_and_clicking_follow_the_phones_mode() {
        let window = || crate::agent::pc::Target { hwnd: 1, pid: 1, label: "Claude Code (windowsterminal)".into() };
        let browse = Action::BrowserUse { target: window(), element: "Senden".into(), kind: None, index: 0, text: None, submit: true };
        assert_eq!(tier(&browse, &[]), Tier::Approve);
        let typing = Action::SendInput { target: window(), keys: Vec::new(), repeat: 1, text: Some("Verbessere die Model Texture".into()), submit: true };
        assert_eq!(tier(&typing, &[]), Tier::Approve);
        assert!(!always_asked(&typing));
        let shell = Action::PowerShell { command: "Get-Date".into(), purpose: "Uhrzeit".into() };
        assert_eq!(tier(&shell, &[]), Tier::Approve);
        assert!(always_asked(&shell));
    }

    #[test]
    fn mouse_keyboard_and_games_work_from_the_phone() {
        use crate::control::{McTask, MouseAction, Point};
        let point = || Point { x: 10, y: 10, radius: 20, what: "OK".into(), on: None };
        let mouse = |action| Action::Mouse { action, point: point(), to: None, amount: 0, window: "Bilder (mspaint)".into() };
        assert_eq!(tier(&mouse(MouseAction::Click), &[]), Tier::Approve);
        assert_eq!(tier(&mouse(MouseAction::Move), &[]), Tier::Free);
        let steps = |action| Action::MouseSteps(vec![crate::control::MouseStep { action, points: vec![(1, 1)], amount: 0, window: "Bilder (mspaint)".into(), on: None }]);
        assert_eq!((tier(&steps(MouseAction::Click), &[]), tier(&steps(MouseAction::Move), &[])), (Tier::Approve, Tier::Free));
        assert_eq!(tier(&Action::Minecraft(McTask::Status), &[]), Tier::Free);
        assert_eq!(tier(&Action::Minecraft(McTask::ChopTrees { radius: 32, max_trees: 5 }), &[]), Tier::Approve);
        assert_eq!(tier(&Action::GameControl { steps: Vec::new(), view: true }, &[]), Tier::Free);
        // Nobody is at the PC to click the marked spot.
        let show = |wait| Action::ShowOnScreen { point: point(), label: "Hier".into(), step: None, wait, timeout: 30 };
        assert_eq!(tier(&show(false), &[]), Tier::Free);
        assert_eq!(tier(&show(true), &[]), Tier::Never);
    }

    #[test]
    fn pronunciations_are_read_freely_and_changed_with_approval() {
        assert_eq!(tier(&Action::ListPronunciations, &[]), Tier::Free);
        assert_eq!(tier(&Action::LookupPronunciation("Willow".into()), &[]), Tier::Free);
        assert_eq!(tier(&Action::SavePronunciation(crate::pronunciation::Draft::default()), &[]), Tier::Approve);
        assert_eq!(tier(&Action::DeletePronunciation { id: "say-1".into(), word: "Willow".into() }, &[]), Tier::Approve);
    }
}
