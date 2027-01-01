//! Nebula Office Notes as an app for Windows, macOS, Linux, Android and iOS.

#[cfg(desktop)]
mod desktop;

use std::borrow::Cow;
use std::io::Write;

use nebula_storage::{Entry, Storage};
use percent_encoding::percent_decode_str;
use serde::Deserialize;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_fs::{FsExt, OpenOptions};
use tauri_plugin_opener::OpenerExt;

fn text(err: impl std::fmt::Display) -> String {
    err.to_string()
}

/// A raw request's bytes and one of its percent-encoded headers.
fn raw_body<'a>(request: &'a Request<'_>, header: &str) -> Result<(String, Cow<'a, [u8]>), String> {
    let bytes = match request.body() {
        InvokeBody::Raw(bytes) => Cow::Borrowed(bytes.as_slice()),
        // Android can't send raw bytes: they arrive as a list of numbers.
        InvokeBody::Json(list) => Cow::Owned(Vec::<u8>::deserialize(list).map_err(|_| "expected raw bytes")?),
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
    storage.write(&path, &bytes).map_err(text)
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
    // On a phone the target is not a path, but a document another app keeps.
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    app.fs().open(target, options).and_then(|mut file| file.write_all(&bytes)).map_err(text)?;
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = desktop::setup(builder);
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            app.manage(Storage::open(app.path().app_data_dir()?.join("notes"))?);
            #[cfg(desktop)]
            desktop::show_anyway(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            storage_read,
            storage_exists,
            storage_write,
            storage_remove,
            storage_list,
            save_file,
            open_external,
            #[cfg(desktop)]
            desktop::show_window,
            #[cfg(desktop)]
            desktop::update_download,
            #[cfg(desktop)]
            desktop::update_restart,
            #[cfg(desktop)]
            desktop::update_discard,
            #[cfg(desktop)]
            desktop::close_window,
            #[cfg(desktop)]
            desktop::keep_window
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
