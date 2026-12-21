//! Self-updates. Releases are signed NSIS installers published next to a
//! `latest.json` manifest. The update source is configurable — a GitHub
//! "owner/repo" (raw files on the main branch) or a full HTTPS URL — and every
//! download is verified against the public key built into the app before it is
//! installed. On Windows the installer closes NOVA, updates it in place and
//! starts it again.

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::AppHandle;
use tauri_plugin_updater::{Update, UpdaterExt};
use url::Url;

type CommandResult<T> = Result<T, String>;

/// The update found by the last check, waiting for the user (or the countdown) to install it.
#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<Update>>);

/// An update was found and waits: the main window's page counts down to it, so that page must stay.
pub fn waiting<R: tauri::Runtime>(app: &AppHandle<R>) -> bool {
    use tauri::Manager;
    app.state::<PendingUpdate>().0.lock().is_ok_and(|pending| pending.is_some())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    current_version: String,
    notes: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum InstallEvent {
    Progress { downloaded: u64, total: Option<u64> },
    Installing,
}

fn is_github_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && !value.starts_with('.')
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Resolves the configured source to the manifest URL.
///
/// - `owner/repo` → `https://raw.githubusercontent.com/owner/repo/main/releases/latest.json`
/// - `https://…` → used as is
/// - `http://localhost…` / `http://127.0.0.1…` → allowed for local testing only
pub fn manifest_url(source: &str) -> CommandResult<Url> {
    let source = source.trim().trim_end_matches('/');
    if source.contains("://") {
        let url = Url::parse(source).map_err(|_| "Das ist keine gültige Adresse für Updates".to_string())?;
        let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1"));
        return match url.scheme() {
            "https" => Ok(url),
            "http" if local => Ok(url),
            _ => Err("Adressen für Updates brauchen https".into()),
        };
    }
    let source = source.strip_prefix("github.com/").unwrap_or(source);
    let mut parts = source.split('/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(owner), Some(repo), None) if is_github_name(owner) && is_github_name(repo) => {
            Url::parse(&format!("https://raw.githubusercontent.com/{owner}/{repo}/main/releases/latest.json")).map_err(|e| e.to_string())
        }
        _ => Err("Gib das GitHub-Repository als Besitzer/Name ein, z. B. lucawarmers/nova".into()),
    }
}

fn describe(error: tauri_plugin_updater::Error) -> String {
    let message = error.to_string();
    if message.contains("404") || message.contains("Not Found") {
        "Unter dieser Adresse gibt es noch keine Version".into()
    } else if message.to_lowercase().contains("signature") {
        "Die Signatur des Updates ist ungültig, darum wurde es nicht installiert".into()
    } else if message.contains("error sending request") {
        "Keine Verbindung. Bist du online?".into()
    } else {
        message
    }
}

#[tauri::command]
pub async fn update_check(app: AppHandle, pending: tauri::State<'_, PendingUpdate>, source: String) -> CommandResult<Option<UpdateInfo>> {
    let endpoint = manifest_url(&source)?;
    let updater = app
        .updater_builder()
        .endpoints(vec![endpoint])
        .map_err(describe)?
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(describe)?;
    let update = updater.check().await.map_err(describe)?;
    let info = update.as_ref().map(|u| UpdateInfo {
        version: u.version.clone(),
        current_version: u.current_version.clone(),
        notes: u.body.clone().filter(|b| !b.trim().is_empty()),
    });
    *pending.0.lock().map_err(|_| "update state lock poisoned")? = update;
    Ok(info)
}

/// Downloads, verifies and installs the pending update. On Windows the process
/// exits while the installer runs, and the installer starts NOVA again.
#[tauri::command]
pub async fn update_install(app: tauri::AppHandle, pending: tauri::State<'_, PendingUpdate>, on_event: Channel<InstallEvent>) -> CommandResult<()> {
    let mut update = pending
        .0
        .lock()
        .map_err(|_| "update state lock poisoned")?
        .take()
        .ok_or("Such zuerst nach Updates")?;
    // The check's 30 seconds are too short for a whole download on a slow line.
    update.timeout = None;
    let mut downloaded = 0u64;
    let installer = update
        .download(
            |chunk, total| {
                downloaded += chunk as u64;
                let _ = on_event.send(InstallEvent::Progress { downloaded, total });
            },
            || {},
        )
        .await
        .map_err(describe)?;
    let _ = on_event.send(InstallEvent::Installing);
    // Giving Windows back takes a moment, and so does unpacking: on a thread that may wait.
    tauri::async_runtime::spawn_blocking(move || install(|| crate::let_go(&app), || update.install(&installer), || crate::take_up_again(&app)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(describe)
}

/// Starting the installer ends NOVA on the spot, without the steps of a normal end: those come
/// first. When it doesn't start, NOVA goes on as before.
fn install<E>(let_go: impl FnOnce(), start: impl FnOnce() -> Result<(), E>, take_up_again: impl FnOnce()) -> Result<(), E> {
    let_go();
    let started = start();
    if started.is_err() {
        take_up_again();
    }
    started
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_github_sources() {
        assert_eq!(
            manifest_url("lucawarmers/nova").unwrap().as_str(),
            "https://raw.githubusercontent.com/lucawarmers/nova/main/releases/latest.json"
        );
        assert_eq!(
            manifest_url(" github.com/luca-w/NOVA.app/ ").unwrap().as_str(),
            "https://raw.githubusercontent.com/luca-w/NOVA.app/main/releases/latest.json"
        );
    }

    #[test]
    fn windows_is_back_before_the_installer_and_nova_goes_on_without_it() {
        let steps = std::cell::RefCell::new(Vec::new());
        let step = |name: &'static str| steps.borrow_mut().push(name);
        let refused = install(
            || step("back"),
            || {
                step("installer");
                Err("no")
            },
            || step("again"),
        );
        assert_eq!((refused, steps.take()), (Err("no"), vec!["back", "installer", "again"]));
        let started: Result<(), ()> = install(|| step("back"), || Ok(step("installer")), || step("again"));
        assert_eq!((started, steps.take()), (Ok(()), vec!["back", "installer"]));
    }

    #[test]
    fn accepts_https_and_local_http_only() {
        assert!(manifest_url("https://updates.example.com/latest.json").is_ok());
        assert!(manifest_url("http://127.0.0.1:8765/latest.json").is_ok());
        assert!(manifest_url("http://localhost:8765/latest.json").is_ok());
        assert!(manifest_url("http://evil.example/latest.json").is_err());
        assert!(manifest_url("file:///C:/latest.json").is_err());
    }

    #[test]
    fn rejects_malformed_repositories() {
        for bad in ["", "nova", "a/b/c", "../x/y", "owner/re po", "owner/.hidden"] {
            assert!(manifest_url(bad).is_err(), "accepted {bad:?}");
        }
    }
}
