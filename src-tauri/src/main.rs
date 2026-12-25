#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ytdlp;

use pmm_common::settings::Settings;
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use ytdlp::{Failure, Found, YtDlp};

struct Shared {
    yt: YtDlp,
    settings: Settings,
    /// Every file saved since the app opened. The page knows them by their place in this list.
    saved: Mutex<Vec<PathBuf>>,
}

#[derive(Serialize)]
struct Saved {
    id: usize,
    names: Vec<String>,
}

fn save_folder(app: &AppHandle, shared: &Shared) -> PathBuf {
    shared
        .settings
        .get("folder")
        .map(PathBuf::from)
        .filter(|f| f.is_dir())
        .or_else(|| app.path().download_dir().ok())
        .unwrap_or_default()
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Mp4,
    Mp3,
}

#[tauri::command(async)]
fn info(link: String, queued: bool, shared: State<Shared>) -> Result<Found, Failure> {
    shared.yt.info(&link, queued)
}

#[tauri::command(async)]
fn download(
    url: String,
    kind: Kind,
    height: Option<u64>,
    subfolder: Option<String>,
    app: AppHandle,
    shared: State<Shared>,
) -> Result<Saved, Failure> {
    let folder = save_folder(&app, &shared);
    let files = shared.yt.download(&url, matches!(kind, Kind::Mp3), height, &folder, subfolder.as_deref(), |p| {
        let _ = app.emit("progress", p);
    })?;
    let names = files.iter().map(|f| f.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
    let mut saved = shared.saved.lock().unwrap();
    saved.extend(files.into_iter().next_back());
    Ok(Saved { id: saved.len() - 1, names })
}

#[tauri::command(async)]
fn update(shared: State<Shared>) -> Result<(), Failure> {
    shared.yt.update()
}

#[tauri::command(async)]
fn cancel(shared: State<Shared>) {
    shared.yt.cancel()
}

#[tauri::command]
fn folder(app: AppHandle, shared: State<Shared>) -> String {
    save_folder(&app, &shared).to_string_lossy().into_owned()
}

#[tauri::command(async)]
fn choose_folder(window: tauri::WebviewWindow, shared: State<Shared>) -> Result<String, Failure> {
    let app = window.app_handle();
    let now = save_folder(app, &shared);
    let picked = app.dialog().file().set_parent(&window).set_directory(&now).blocking_pick_folder();
    if let Some(path) = picked.and_then(|p| p.into_path().ok()) {
        shared
            .settings
            .set("folder", &path.to_string_lossy())
            .map_err(|_| Failure::new("Could not save the folder choice."))?;
    }
    Ok(save_folder(app, &shared).to_string_lossy().into_owned())
}

#[tauri::command(async)]
fn show_file(id: usize, app: AppHandle, shared: State<Shared>) -> Result<(), Failure> {
    match shared.saved.lock().unwrap().get(id) {
        Some(file) if file.exists() => {
            app.opener().reveal_item_in_dir(file).map_err(|_| Failure::new("Could not open the folder."))
        }
        _ => Err(Failure::new("The file is not there any more.")),
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let tools = app.path().resource_dir()?.join("vendor");
            app.manage(Shared {
                yt: YtDlp::new(tools),
                settings: Settings::new("MMGrab"),
                saved: Mutex::default(),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![info, download, update, cancel, folder, choose_folder, show_file])
        .on_window_event(|window, event| {
            // Do not leave a download running after the window is gone.
            if let tauri::WindowEvent::Destroyed = event {
                window.state::<Shared>().yt.close();
            }
        })
        .run(tauri::generate_context!())
        .expect("MMGrab could not start");
}
