import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { Store } from '../src/data/store.js';
import { memoryBackend } from '../src/data/backend.js';
import { nativeBackend } from '../src/data/native-backend.js';
import { onNativeClose, openExternal, showNativeWindow } from '../src/lib/native.js';
import { Dictation } from '../src/ui/dictation.js';
import { startUpdates, setAutoUpdate } from '../src/ui/updates.js';
import { App } from '../src/ui/app.js';

/** Stands in for the Rust side: the same commands over a Map of files. */
function fakeTauri() {
  const files = new Map();
  const calls = [];
  const commands = {
    storage_read: ({ path }) => (files.get(path) ?? new Uint8Array()).slice().buffer,
    storage_exists: ({ path }) => files.has(path),
    storage_write: (bytes, { headers }) => void files.set(decodeURIComponent(headers.path), bytes),
    storage_remove: ({ path }) => void files.delete(path),
    storage_list: ({ dir }) => [...files.keys()].filter((k) => k.startsWith(`${dir}/`)).map((k) => ({ name: k.slice(dir.length + 1), isDir: false })),
  };
  window.__TAURI_INTERNALS__ = {
    invoke: async (cmd, args, options) => {
      calls.push([cmd, args]);
      return commands[cmd]?.(args, options);
    },
  };
  return { files, calls };
}

let tauri;
beforeEach(() => {
  tauri = fakeTauri();
});
afterEach(() => {
  delete window.__TAURI_INTERNALS__;
  delete window.__nebulaClose;
  vi.restoreAllMocks();
});

describe('storage in the desktop app', () => {
  it('keeps notebooks across a restart', async () => {
    const first = new Store(nativeBackend(), { saveDelay: 0 });
    await first.load({ defaultName: 'My Notebook' });
    const [{ section }] = first.allSections();
    const page = first.createPage(section.id, { title: 'Reunión', outlines: [{ id: 'o', x: 0, y: 0, html: '<p>ñandú 🚀</p>' }] });
    await first.flush();
    const second = new Store(nativeBackend(), { saveDelay: 0 });
    await second.load({ defaultName: 'Other' });
    const again = await second.loadPage(page.id);
    const [{ notebook }] = second.allSections();
    expect(notebook.name).toBe('My Notebook');
    expect(again.title).toBe('Reunión');
    expect(again.outlines[0].html).toContain('ñandú 🚀');
  });

  it('reads missing files as null and gives attachments their type back', async () => {
    const backend = nativeBackend();
    expect(await backend.readJSON('pages/none.json')).toBe(null);
    expect(await backend.readBlob('assets/none.png')).toBe(null);
    await backend.writeBlob('assets/a.png', new Blob([new Uint8Array([1, 2, 255])]));
    const blob = await backend.readBlob('assets/a.png');
    expect(blob.type).toBe('image/png');
    expect([...new Uint8Array(await blob.arrayBuffer())]).toEqual([1, 2, 255]);
  });
});

describe('the desktop window', () => {
  it('closes once the notes are saved, and stays when the person chooses to', async () => {
    onNativeClose(async () => true);
    await window.__nebulaClose();
    onNativeClose(async () => false);
    await window.__nebulaClose();
    expect(tauri.calls.map(([cmd]) => cmd)).toEqual(['close_window', 'keep_window']);
  });

  it('shows its window in the colors of the theme', () => {
    const root = document.documentElement;
    for (const theme of ['dark', 'light']) {
      root.dataset.themeResolved = theme;
      showNativeWindow();
    }
    delete root.dataset.themeResolved;
    expect(tauri.calls).toEqual([['show_window', { dark: true }], ['show_window', { dark: false }]]);
  });

  it('has no dictation, which would send the recording to a speech service', () => {
    window.webkitSpeechRecognition = class {};
    expect(new Dictation({}).supported).toBe(false);
    delete window.__TAURI_INTERNALS__;
    expect(new Dictation({}).supported).toBe(true);
    delete window.webkitSpeechRecognition;
  });

  it('hands links to the system instead of opening a window', async () => {
    const open = vi.spyOn(window, 'open').mockReturnValue(null);
    await openExternal('https://nebulasyst.com');
    expect(tauri.calls).toEqual([['open_external', { url: 'https://nebulasyst.com' }]]);
    expect(open).not.toHaveBeenCalled();
  });
});

describe('Share without a server', () => {
  it('leaves out read-only links but keeps export', async () => {
    delete window.__TAURI_INTERNALS__;
    document.body.innerHTML = '<div id="app"></div><div id="live-region"></div>';
    const { readURL, ...backend } = memoryBackend();
    const store = new Store(backend, { saveDelay: 0 });
    await store.load({ defaultName: 'My Notebook' });
    const app = new App(document.getElementById('app'), { store });
    await app.start();
    await vi.waitFor(() => expect(app.editor.page).toBeTruthy());
    app.shareDialog();
    const labels = [...document.querySelectorAll('dialog button')].map((b) => b.textContent);
    expect(labels).not.toContain('Create Link');
    expect(labels).toContain('Export');
    app.destroy();
  });
});

describe('updates in the desktop app', () => {
  const names = () => tauri.calls.map(([name]) => name);
  const settle = () => new Promise((resolve) => setTimeout(resolve));
  let next;
  beforeEach(() => {
    next = '9.9.9';
    vi.spyOn(globalThis, 'setInterval').mockReturnValue(0);
    const { invoke } = window.__TAURI_INTERNALS__;
    window.__TAURI_INTERNALS__.invoke = async (cmd, ...rest) => {
      await invoke(cmd, ...rest);
      if (cmd !== 'update_download') return undefined;
      if (next instanceof Error) throw next;
      return next;
    };
  });
  afterEach(async () => {
    await setAutoUpdate(false);
    next = null;
    await setAutoUpdate(true);
    document.querySelectorAll('.toast').forEach((el) => el.remove());
  });

  it('offers to restart, and saves first', async () => {
    let mayRestart = false;
    startUpdates(async () => mayRestart);
    await settle();
    const button = document.querySelector('.toast-action');
    expect(document.querySelector('.toast').textContent).toContain('9.9.9');
    button.click();
    await settle();
    expect(names()).not.toContain('update_restart');
    mayRestart = true;
    button.click();
    await settle();
    expect(names()).toContain('update_restart');
  });

  it('says nothing when it is up to date or offline', async () => {
    for (const answer of [null, new Error('offline')]) {
      next = answer;
      await setAutoUpdate(true);
    }
    expect(document.querySelector('.toast')).toBeNull();
  });

  it('neither checks nor installs once turned off', async () => {
    await setAutoUpdate(false);
    expect(names()).toEqual(['update_discard']);
    startUpdates(async () => true);
    await settle();
    expect(names()).not.toContain('update_download');
  });
});
