//! What the page "Desktop" can ask for about folders. Ids come from its scan of the desktop
//! (`icons::commands`).

use std::collections::BTreeSet;
use std::path::PathBuf;

use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use super::super::icons::commands::{paths_of, run};
use super::super::icons::{alone, explorer, pictures, shelf_folder, Left, Outcome};
use super::{draw, FolderLook, Place};
use crate::storage::Database;
use crate::windows_look::only_main;

/// Every style next to every other, plus one for each folder on a very full desktop.
const MOST: usize = 500;

/// Draws a folder in each of these looks, for the preview. Nothing changes.
#[tauri::command]
pub async fn windows_folders_pictures<R: Runtime>(window: WebviewWindow<R>, looks: Vec<FolderLook>, size: usize) -> Result<Vec<String>, String> {
    only_main(&window)?;
    if !(16..=256).contains(&size) || looks.len() > MOST {
        return Err("Diese Vorschau kennt NOVA nicht.".into());
    }
    let looks = looks.into_iter().map(FolderLook::checked).collect::<Result<Vec<_>, _>>()?;
    run(move || looks.iter().map(|look| pictures::address(&draw::draw(look, size))).collect()).await
}

/// Gives these folders this look.
#[tauri::command]
pub async fn windows_folders_apply<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, ids: Vec<String>, look: FolderLook) -> Result<Outcome, String> {
    only_main(&window)?;
    let (folders, look) = (paths_of(&ids)?, look.checked()?);
    run(move || {
        let _one = alone();
        let db = app.state::<Database>();
        let place = Place { db: &db, root: shelf_folder(&app)? };
        place.recover()?;
        let mut outcome = Outcome::default();
        for folder in &folders {
            match place.dress(folder, &look) {
                Ok(()) => outcome.dressed += 1,
                Err(skip) => outcome.left.push(Left::of(folder, skip)),
            }
            explorer::folder_changed(folder);
        }
        pictures::clear();
        Ok(outcome)
    })
    .await
}

/// "Original" for these folders.
#[tauri::command]
pub async fn windows_folders_restore<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, ids: Vec<String>) -> Result<Outcome, String> {
    only_main(&window)?;
    let folders: BTreeSet<PathBuf> = paths_of(&ids)?.into_iter().collect();
    run(move || {
        let _one = alone();
        let db = app.state::<Database>();
        let (done, skipped) = Place { db: &db, root: shelf_folder(&app)? }.back(Some(&folders), explorer::desktop().as_deref())?;
        done.iter().for_each(|folder| explorer::folder_changed(folder));
        pictures::clear();
        Ok(Outcome { back: done.len(), left: skipped.iter().map(|(path, skip)| Left::of(path, *skip)).collect(), ..Outcome::default() })
    })
    .await
}
