import './styles/tokens.css';
import './styles/icons.css';
import './styles/components.css';
import './styles/shell.css';
import './styles/page.css';
import './styles/features.css';
import { h } from './lib/dom.js';
import { icon } from './lib/icons.js';
import { applyTheme, onThemeChange, resolvedTheme } from './ui/prefs.js';
import { Store } from './data/store.js';
import { localBackend } from './data/local-backend.js';
import { App } from './ui/app.js';
import { confirmDialog } from './ui/dialog.js';
import { startUpdates } from './ui/updates.js';
import { APP_NAME } from './lib/app-info.js';
import { isNative, onNativeClose, showNativeWindow } from './lib/native.js';
import { followScreen, isMobileApp, onBackButton, setScreenTheme } from './lib/mobile.js';

const root = document.getElementById('app');
applyTheme();
followScreen();
setScreenTheme(resolvedTheme() === 'dark');
onThemeChange((theme) => setScreenTheme(theme === 'dark'));

function screen(...children) {
  root.removeAttribute('aria-busy');
  root.replaceChildren(h('main.splash', { id: 'main' }, ...children));
}

function loading(text = 'Opening your notebooks...') {
  root.setAttribute('aria-busy', 'true');
  root.replaceChildren(h('div.splash', { role: 'status' }, h('img.splash-logo', { src: './favicon.svg', alt: '' }), h('div.spinner'), h('p', text)));
}

function errorScreen(title, message, retry) {
  screen(
    h('div.splash-icon', icon('cloudOff', 32)),
    h('h1.splash-title', title),
    h('p.splash-sub', message),
    retry ? h('button.btn.primary.splash-cta', { type: 'button', onclick: retry }, 'Try again') : null,
  );
}

/** Files on disk in the desktop app, IndexedDB in a browser. */
async function openBackend() {
  if (isNative()) return (await import('./data/native-backend.js')).nativeBackend();
  // Asks the browser not to clear the notebooks when the disk runs low.
  navigator.storage?.persist?.().catch(() => {});
  return localBackend();
}

/** Writes everything pending. Resolves false when the person chooses to stay. */
async function saveBeforeClose(app, store) {
  app.editor.flush();
  await store.flush().catch(() => {});
  if (!store.hasUnsaved()) return true;
  return confirmDialog({ title: 'Close without saving?', message: "Some changes couldn't be saved and will be lost.", okLabel: 'Close', danger: true });
}

async function boot() {
  loading();
  if (!isMobileApp()) showNativeWindow();
  let store;
  try {
    store = new Store(await openBackend());
    await store.load({ defaultName: 'My Notebook' });
  } catch (err) {
    console.error(err);
    errorScreen("Couldn't open your notebooks", isNative() ? 'The notes folder on this device could not be read.' : `${APP_NAME} keeps your notes in this browser's storage, which is not available. Private windows often block it.`, () => location.reload());
    return;
  }
  const app = new App(root, { store });
  window.notesApp = app;
  onNativeClose(() => saveBeforeClose(app, store));
  onBackButton(() => app.goBack());
  await app.start();
  startUpdates(() => saveBeforeClose(app, store));
}

boot();
