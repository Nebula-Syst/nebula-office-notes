import { invoke } from '@tauri-apps/api/core';

/** True inside the desktop app (Tauri), false in a browser. */
export const isNative = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** Opens a web, mail or phone link outside the app. */
export function openExternal(url) {
  if (isNative()) return invoke('open_external', { url });
  window.open(url, '_blank', 'noopener,noreferrer');
  return Promise.resolve();
}

/** Asks where to save a file, in the desktop app. Resolves false when cancelled. */
export async function saveNative(name, blob) {
  return invoke('save_file', new Uint8Array(await blob.arrayBuffer()), { headers: { name: encodeURIComponent(name) } });
}

/** Shows the desktop window, which stays hidden until there is something to see. */
export function showNativeWindow() {
  if (!isNative()) return;
  invoke('show_window', { dark: document.documentElement.dataset.themeResolved === 'dark' }).catch((err) => console.error(err));
}

/**
 * The desktop window asks before it closes: `save` writes what is pending and
 * resolves true when the window may go.
 */
export function onNativeClose(save) {
  if (!isNative()) return;
  window.__nebulaClose = async () => {
    if (await save()) await invoke('close_window');
    else await invoke('keep_window');
  };
}
