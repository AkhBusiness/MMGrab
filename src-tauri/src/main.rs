#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod store;
mod window;
mod ytdlp;

use pmm_common::settings::Settings;
use serde::Serialize;
use serde_json::{json, Value};
use std::{collections::HashMap, path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use store::Store;
use ytdlp::{Failure, Found, Wanted, YtDlp};

struct Shared {
    yt: YtDlp,
    settings: Settings,
    store: Store,
    /// The files of every download since the app opened. The page knows them by their place in this list.
    saved: Mutex<Vec<Vec<PathBuf>>>,
}

#[derive(Serialize)]
struct Saved {
    id: usize,
    count: usize,
    subtitles: Option<bool>,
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

#[tauri::command(async)]
fn info(link: String, queued: bool, shared: State<Shared>) -> Result<Found, Failure> {
    shared.yt.info(&link, queued)
}

#[tauri::command(async)]
fn download(wanted: Wanted, app: AppHandle, shared: State<Shared>) -> Result<Saved, Failure> {
    let folder = save_folder(&app, &shared);
    let done = shared.yt.download(&wanted, &folder, |p| {
        let _ = app.emit("progress", p);
    })?;
    let count = done.files.len();
    let mut saved = shared.saved.lock().unwrap();
    saved.push(done.files);
    Ok(Saved { id: saved.len() - 1, count, subtitles: done.subtitles })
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
    let files = shared.saved.lock().unwrap().get(id).cloned().unwrap_or_default();
    match files.iter().rev().find(|f| f.exists()) {
        Some(file) => app.opener().reveal_item_in_dir(file).map_err(|_| Failure::new("Could not open the folder.")),
        None => Err(Failure::new("The file was deleted or moved.")),
    }
}

/// The downloads that no longer have all their files.
#[tauri::command(async)]
fn missing(shared: State<Shared>) -> Vec<usize> {
    let saved = shared.saved.lock().unwrap().clone();
    saved.iter().enumerate().filter(|(_, files)| files.iter().any(|f| !f.exists())).map(|(id, _)| id).collect()
}

#[tauri::command(async)]
fn open_folder(app: AppHandle, shared: State<Shared>) -> Result<(), Failure> {
    let folder = save_folder(&app, &shared);
    app.opener().open_path(folder.to_string_lossy(), None::<&str>).map_err(|_| Failure::new("Could not open the folder."))
}

/// Deletes what a cancelled download left behind.
#[tauri::command(async)]
fn discard(id: String, shared: State<Shared>) {
    shared.yt.discard(&id)
}

/// The page knows saved files only by number, so their paths are added here and taken out again on loading.
#[tauri::command(async)]
fn save_queue(mut items: Vec<Value>, shared: State<Shared>) -> Result<(), Failure> {
    let saved = shared.saved.lock().unwrap().clone();
    for item in &mut items {
        let files = item["saved"].as_u64().and_then(|id| saved.get(id as usize));
        if let Some(files) = files {
            item["files"] = json!(files);
        }
    }
    let more = if items.is_empty() { Value::Null } else { shared.yt.remember() };
    shared.store.save(&json!({ "items": items, "more": more })).map_err(|_| Failure::new("Could not save the queue."))
}

#[tauri::command(async)]
fn load_queue(shared: State<Shared>) -> Vec<Value> {
    let mut all = shared.store.load();
    shared.yt.restore(&all["more"]);
    let mut items = all["items"].as_array_mut().map(std::mem::take).unwrap_or_default();
    items.retain(Value::is_object);
    let mut saved = shared.saved.lock().unwrap();
    for item in &mut items {
        let files: Vec<PathBuf> = serde_json::from_value(item["files"].take()).unwrap_or_default();
        item["saved"] = if files.is_empty() { Value::Null } else { json!(saved.len()) };
        if !files.is_empty() {
            saved.push(files);
        }
    }
    items
}

#[tauri::command(async)]
fn open_release(app: AppHandle) -> Result<(), Failure> {
    let page = "https://github.com/AkhBusiness/MMGrab/releases/latest";
    app.opener().open_url(page, None::<&str>).map_err(|_| Failure::new("Could not open the download page."))
}

/// What the page may keep in the settings file.
const CHOICES: [&str; 6] = ["language", "quality", "subtitles", "theme", "quick", "notify"];

#[tauri::command]
fn settings(app: AppHandle, shared: State<Shared>) -> HashMap<&'static str, String> {
    let mut all: HashMap<_, _> = CHOICES.iter().filter_map(|key| Some((*key, shared.settings.get(key)?))).collect();
    all.insert("version", app.package_info().version.to_string());
    all
}

#[tauri::command]
fn set_setting(key: String, value: String, window: tauri::WebviewWindow, shared: State<Shared>) -> Result<(), Failure> {
    let failed = || Failure::new("Could not save the setting.");
    if !CHOICES.contains(&key.as_str()) {
        return Err(failed());
    }
    if key == "theme" {
        let _ = window.set_theme(window::theme(Some(&value)));
    }
    shared.settings.set(&key, &value).map_err(|_| failed())
}

/// yt-dlp unpacks itself in the temp folder, and part of it fails when that path has letters from
/// outside the system's own alphabet, as with an Arabic user name. The short form of the path has none.
#[cfg(windows)]
fn use_plain_temp_folder() {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    #[link(name = "kernel32")]
    extern "system" {
        fn GetShortPathNameW(long: *const u16, short: *mut u16, size: u32) -> u32;
    }
    let temp = std::env::temp_dir();
    if temp.to_string_lossy().is_ascii() {
        return;
    }
    let long: Vec<u16> = temp.as_os_str().encode_wide().chain([0]).collect();
    let mut short = [0u16; 1024];
    // SAFETY: `long` ends with a zero, and the size given is that of `short`.
    let length = unsafe { GetShortPathNameW(long.as_ptr(), short.as_mut_ptr(), short.len() as u32) } as usize;
    if length > 0 && length < short.len() {
        let short = std::ffi::OsString::from_wide(&short[..length]);
        std::env::set_var("TEMP", &short);
        std::env::set_var("TMP", &short);
    }
}

fn main() {
    #[cfg(windows)]
    use_plain_temp_folder();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let tools = app.path().resource_dir()?.join("vendor");
            let settings = Settings::new("MMGrab");
            let (theme, place) = (settings.get("theme"), settings.get("window"));
            app.manage(Shared {
                yt: YtDlp::new(tools),
                settings,
                // The same folder as the settings.
                store: Store::new(&std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("MMGrab")),
                saved: Mutex::default(),
            });
            window::open(app.handle(), window::theme(theme.as_deref()), place.as_deref())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            info, download, update, cancel, folder, choose_folder, open_folder, show_file, missing, settings, set_setting,
            discard, save_queue, load_queue, open_release, window::taskbar, window::notify
        ])
        .on_window_event(|window, event| {
            let shared = window.state::<Shared>();
            match event {
                tauri::WindowEvent::CloseRequested { .. } => {
                    if let Some(place) = window::place(window) {
                        let _ = shared.settings.set("window", &place);
                    }
                }
                // Do not leave a download running after the window is gone.
                tauri::WindowEvent::Destroyed => shared.yt.close(),
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("MMGrab could not start");
}
