import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { Store } from '../src/data/store.js';
import { memoryBackend } from '../src/data/backend.js';
import { followScreen, isMobileApp, onBackButton, printPage, setScreenTheme } from '../src/lib/mobile.js';
import { startUpdates } from '../src/ui/updates.js';
import { aboutDialog } from '../src/ui/features.js';
import { App } from '../src/ui/app.js';

const ANDROID = 'Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36 Chrome/133.0 Mobile Safari/537.36';
let invoke;

beforeEach(() => {
  invoke = vi.fn(async () => undefined);
  window.__TAURI_INTERNALS__ = { invoke };
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(ANDROID);
});
afterEach(() => {
  delete window.__TAURI_INTERNALS__;
  delete window.NebulaScreen;
  delete window.__nebulaBack;
  document.documentElement.removeAttribute('style');
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

describe('the app on a phone', () => {
  it('is told apart from the desktop app and from a phone\'s browser', () => {
    expect(isMobileApp()).toBe(true);
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Windows NT 10.0; Win64; x64)');
    expect(isMobileApp()).toBe(false);
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(ANDROID);
    delete window.__TAURI_INTERNALS__;
    expect(isMobileApp()).toBe(false);
  });

  it('leaves updates to the system', async () => {
    startUpdates(async () => true);
    await new Promise((resolve) => setTimeout(resolve));
    expect(invoke).not.toHaveBeenCalled();
    aboutDialog();
    expect(document.querySelector('dialog').textContent).not.toContain('Update automatically');
  });

  it('follows the size of the system bars', () => {
    let margins = '24,0,48,0';
    window.NebulaScreen = { margins: () => margins };
    followScreen();
    const inset = (side) => document.documentElement.style.getPropertyValue(`--inset-${side}`);
    expect([inset('top'), inset('bottom')]).toEqual(['24px', '48px']);
    margins = '24,0,0,0';
    window.dispatchEvent(new Event('nebula-screen'));
    expect(inset('bottom')).toBe('0px');
  });

  it('prints and colors the bars through Android', () => {
    window.NebulaScreen = { print: vi.fn(), dark: vi.fn() };
    printPage('');
    setScreenTheme(true);
    expect(window.NebulaScreen.print).toHaveBeenCalledWith('Notes');
    expect(window.NebulaScreen.dark).toHaveBeenCalledWith(true);
  });
});

describe('the Back button', () => {
  let app;
  beforeEach(async () => {
    window.innerWidth = 412;
    document.body.innerHTML = '<div id="app"></div><div id="live-region"></div>';
    const store = new Store(memoryBackend(), { saveDelay: 0 });
    await store.load({ defaultName: 'My Notebook' });
    app = new App(document.getElementById('app'), { store });
    await app.start();
    await vi.waitFor(() => expect(app.editor.page).toBeTruthy());
    onBackButton(() => app.goBack());
  });
  afterEach(() => {
    app.destroy();
    window.innerWidth = 1024;
  });
  const back = () => window.__nebulaBack();
  const view = () => app.root.dataset.mobileView;

  it('goes up one level at a time, and then leaves the app', () => {
    app.setMobileView('page');
    expect(back()).toBe(true);
    expect(view()).toBe('pages');
    expect(back()).toBe(true);
    expect(view()).toBe('sections');
    expect(back()).toBe(false);
  });

  it('first closes what is on top of the page', () => {
    app.setMobileView('page');
    app.find.open();
    app.runCommand('about');
    expect(document.querySelector('dialog[open]')).toBeTruthy();
    back();
    expect(document.querySelector('dialog[open]')).toBeNull();
    expect(app.find.el.hidden).toBe(false);
    back();
    expect(app.find.el.hidden).toBe(true);
    app.mobileMore.click();
    const labels = [...document.querySelectorAll('[role^="menuitem"] .menu-label')].map((el) => el.textContent);
    expect(new Set(labels).size).toBe(labels.length);
    back();
    expect(document.querySelector('[role="menu"]')).toBeNull();
    expect(view()).toBe('page');
  });
});
