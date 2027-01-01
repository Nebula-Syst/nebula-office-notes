import { invoke } from '@tauri-apps/api/core';
import { isNative } from '../lib/native.js';
import { isMobileApp } from '../lib/mobile.js';
import { prefs, setPref } from './prefs.js';
import { toast } from './toast.js';

const CHECK_EVERY = 6 * 60 * 60 * 1000;
let save = async () => true;
let announced = null;

/**
 * Downloads a newer version, if there is one. The desktop app installs it when
 * it closes. Being offline is normal, so a failed check is only logged.
 */
async function check() {
  if (!prefs().autoUpdate) return;
  const version = await invoke('update_download').catch((err) => console.info('Update check failed:', err));
  if (!version) return;
  // Turned off while it was downloading.
  if (!prefs().autoUpdate) return void invoke('update_discard');
  if (version === announced) return;
  announced = version;
  toast(`Version ${version} is ready. It will be installed when you close the app.`, { action: { label: 'Restart Now', run: restart }, duration: 15000 });
}

async function restart() {
  if (!(await save())) return;
  await invoke('update_restart').catch((err) => {
    console.error(err);
    toast("The update couldn't be installed. The app will try again later.", { kind: 'error' });
  });
}

/** Keeps the desktop app up to date. `saveFirst` resolves true when it may restart. */
export function startUpdates(saveFirst) {
  // On a phone the system installs apps, not the app itself.
  if (!isNative() || isMobileApp()) return;
  save = saveFirst;
  check();
  setInterval(check, CHECK_EVERY);
}

export function setAutoUpdate(on) {
  setPref('autoUpdate', on);
  if (on) return check();
  announced = null;
  return invoke('update_discard');
}
