//! What only a desktop window has: a single copy of the app, a first screen that
//! is never blank, saving before it closes, and updates.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tauri::window::Color;
use tauri::{AppHandle, Builder, Manager, State, WebviewWindow, WindowEvent, Wry};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::text;

/// Set while the page saves before the window closes. A second close request
/// goes through, so a page that hangs can't keep the window open.
#[derive(Default)]
pub struct Closing(AtomicBool);

/// A newer version, downloaded and waiting for the app to close.
#[derive(Default)]
pub struct NextVersion(Mutex<Option<(Update, Vec<u8>)>>);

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

/// The page has drawn its first screen. The window starts hidden, because until
/// then it would be blank white. The colors are `--bg-chrome` in tokens.css.
#[tauri::command]
pub fn show_window(window: WebviewWindow, dark: bool) -> Result<(), String> {
    let background = if dark { Color(0x1f, 0x1f, 0x1f, 0xff) } else { Color(0xf5, 0xf5, 0xf5, 0xff) };
    window.set_background_color(Some(background)).map_err(text)?;
    window.show().map_err(text)?;
    window.set_focus().map_err(text)
}

/// Downloads the newest release, unless this is it. Returns its version.
#[tauri::command]
pub async fn update_download(app: AppHandle, next: State<'_, NextVersion>) -> Result<Option<String>, String> {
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
pub fn update_restart(app: AppHandle, next: State<'_, NextVersion>) -> Result<(), String> {
    next.install(true).map_err(text)?;
    app.restart()
}

#[tauri::command]
pub fn update_discard(next: State<'_, NextVersion>) {
    next.get().take();
}

/// The page has saved: the window can go, and a downloaded version goes in.
#[tauri::command(async)]
pub fn close_window(window: WebviewWindow, next: State<'_, NextVersion>) -> Result<(), String> {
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
pub fn keep_window(closing: State<'_, Closing>) {
    closing.0.store(false, Ordering::SeqCst);
}

pub fn setup(builder: Builder<Wry>) -> Builder<Wry> {
    builder
        // Two copies would write the same files: a second start shows the first.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Closing::default())
        .manage(NextVersion::default())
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
}

/// A page that fails to load never asks for its window.
pub fn show_anyway(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else { return };
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        if !window.is_visible().unwrap_or(true) {
            let _ = window.show();
        }
    });
}
