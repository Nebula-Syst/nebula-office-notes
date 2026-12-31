// No console window beside the app on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use nebula_storage::{Entry, Storage};
use percent_encoding::percent_decode_str;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::window::Color;
use tauri::{AppHandle, Manager, State, WebviewWindow, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_updater::{Update, UpdaterExt};

/// Set while the page saves before the window closes. A second close request
/// goes through, so a page that hangs can't keep the window open.
#[derive(Default)]
struct Closing(AtomicBool);

/// A newer version, downloaded and waiting for the app to close.
#[derive(Default)]
struct NextVersion(Mutex<Option<(Update, Vec<u8>)>>);

impl NextVersion {
    fn get(&self) -> MutexGuard<'_, Option<(Update, Vec<u8>)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Installs it, if there is one. On Windows this ends the app: the installer
    /// replaces it, and opens it again when `restart` is set.
    fn install(&self, restart: bool) -> tauri_plugin_updater::Result<()> {
        let Some((update, bytes)) = self.get().take() else { return Ok(()) };
        update.restart_after_install(restart).install(bytes)
    }
}

fn text(err: impl std::fmt::Display) -> String {
    err.to_string()
}

/// A raw request's bytes and one of its percent-encoded headers.
fn raw_body<'a>(request: &'a Request<'_>, header: &str) -> Result<(String, &'a [u8]), String> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected raw bytes".into());
    };
    let value = request.headers().get(header).ok_or_else(|| format!("missing {header}"))?;
    let value = percent_decode_str(value.to_str().map_err(text)?).decode_utf8().map_err(text)?;
    Ok((value.into_owned(), bytes))
}

/// The file's bytes. A missing file reads as empty.
#[tauri::command(async)]
fn storage_read(storage: State<'_, Storage>, path: String) -> Result<Response, String> {
    storage.read(&path).map(|bytes| Response::new(bytes.unwrap_or_default())).map_err(text)
}

#[tauri::command(async)]
fn storage_exists(storage: State<'_, Storage>, path: String) -> Result<bool, String> {
    storage.exists(&path).map_err(text)
}

#[tauri::command(async)]
fn storage_write(storage: State<'_, Storage>, request: Request<'_>) -> Result<(), String> {
    let (path, bytes) = raw_body(&request, "path")?;
    storage.write(&path, bytes).map_err(text)
}

#[tauri::command(async)]
fn storage_remove(storage: State<'_, Storage>, path: String) -> Result<(), String> {
    storage.remove(&path).map_err(text)
}

#[tauri::command(async)]
fn storage_list(storage: State<'_, Storage>, dir: String) -> Result<Vec<Entry>, String> {
    storage.list(&dir).map_err(text)
}

/// Asks where to save an exported file. False when the person cancels.
#[tauri::command(async)]
fn save_file(app: AppHandle, request: Request<'_>) -> Result<bool, String> {
    let (name, bytes) = raw_body(&request, "name")?;
    let Some(target) = app.dialog().file().set_file_name(name).blocking_save_file() else {
        return Ok(false);
    };
    std::fs::write(target.into_path().map_err(text)?, bytes).map_err(text)?;
    Ok(true)
}

/// Opens a link in the default browser or mail app. Notes can hold any link,
/// so only the kinds a page may contain are let through.
#[tauri::command(async)]
fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    if !is_external(&url) {
        return Err("this kind of link can't be opened".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(text)
}

fn is_external(url: &str) -> bool {
    let scheme = url.split(':').next().unwrap_or_default().to_ascii_lowercase();
    url.contains(':') && matches!(scheme.as_str(), "http" | "https" | "mailto" | "tel")
}

/// The page has drawn its first screen. The window starts hidden, because until
/// then it would be blank white. The colors are `--bg-chrome` in tokens.css.
#[tauri::command]
fn show_window(window: WebviewWindow, dark: bool) -> Result<(), String> {
    let background = if dark { Color(0x1f, 0x1f, 0x1f, 0xff) } else { Color(0xf5, 0xf5, 0xf5, 0xff) };
    window.set_background_color(Some(background)).map_err(text)?;
    window.show().map_err(text)?;
    window.set_focus().map_err(text)
}

/// Downloads the newest release, unless this is it. Returns its version.
#[tauri::command]
async fn update_download(app: AppHandle, next: State<'_, NextVersion>) -> Result<Option<String>, String> {
    let Some(update) = app.updater().map_err(text)?.check().await.map_err(text)? else { return Ok(None) };
    let version = update.version.clone();
    let ready = next.get().as_ref().is_some_and(|(ready, _)| ready.version == version);
    if !ready {
        let bytes = update.download(|_, _| {}, || {}).await.map_err(text)?;
        *next.get() = Some((update, bytes));
    }
    Ok(Some(version))
}

/// Installs the downloaded version now and opens it.
#[tauri::command(async)]
fn update_restart(app: AppHandle, next: State<'_, NextVersion>) -> Result<(), String> {
    next.install(true).map_err(text)?;
    app.restart()
}

#[tauri::command]
fn update_discard(next: State<'_, NextVersion>) {
    next.get().take();
}

/// The page has saved: the window can go, and a downloaded version goes in.
#[tauri::command(async)]
fn close_window(window: WebviewWindow, next: State<'_, NextVersion>) -> Result<(), String> {
    if next.get().is_some() {
        window.hide().map_err(text)?;
        if let Err(err) = next.install(false) {
            eprintln!("could not install the update: {err}");
        }
    }
    window.destroy().map_err(text)
}

/// The person chose to stay.
#[tauri::command]
fn keep_window(closing: State<'_, Closing>) {
    closing.0.store(false, Ordering::SeqCst);
}

fn main() {
    tauri::Builder::default()
        // Two copies would write the same files: a second start shows the first.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Closing::default())
        .manage(NextVersion::default())
        .setup(|app| {
            app.manage(Storage::open(app.path().app_data_dir()?.join("notes"))?);
            // A page that fails to load never asks for its window.
            if let Some(window) = app.get_webview_window("main") {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(5));
                    if !window.is_visible().unwrap_or(true) {
                        let _ = window.show();
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            let WindowEvent::CloseRequested { api, .. } = event else { return };
            if window.state::<Closing>().0.swap(true, Ordering::SeqCst) {
                return;
            }
            let Some(page) = window.app_handle().get_webview_window(window.label()) else { return };
            // Before the app has started there is nothing to save.
            let ask = "window.__nebulaClose ? window.__nebulaClose() : window.__TAURI_INTERNALS__.invoke('close_window')";
            if page.eval(ask).is_ok() {
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            storage_read,
            storage_exists,
            storage_write,
            storage_remove,
            storage_list,
            save_file,
            open_external,
            show_window,
            update_download,
            update_restart,
            update_discard,
            close_window,
            keep_window
        ])
        .run(tauri::generate_context!())
        .expect("could not start Nebula Office Notes");
}

#[cfg(test)]
mod tests {
    use super::is_external;

    #[test]
    fn opens_only_web_mail_and_phone_links() {
        for url in ["https://nebulasyst.com", "HTTP://x", "mailto:a@b.c", "tel:123"] {
            assert!(is_external(url), "{url}");
        }
        for url in ["file:///C:/Windows/System32/calc.exe", "javascript:alert(1)", "ms-settings:", "https", "C:\\x.exe", ""] {
            assert!(!is_external(url), "{url}");
        }
    }
}
