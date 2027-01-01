import { isNative } from './native.js';

/** True in the Android and iOS apps. An iPad calls itself a Mac, but has a touch screen. */
export const isMobileApp = () => isNative() && (/Android|iPhone|iPad/.test(navigator.userAgent) || (/Mac/.test(navigator.userAgent) && navigator.maxTouchPoints > 1));

/** Android's own side (scripts/android/MainActivity.kt); undefined elsewhere. */
const screen = () => window.NebulaScreen;

/** Keeps the page clear of the system bars: many WebViews don't say how tall they are. */
export function followScreen() {
  if (!screen()) return;
  const apply = () => {
    const sizes = screen().margins().split(',');
    ['top', 'right', 'bottom', 'left'].forEach((side, i) => document.documentElement.style.setProperty(`--inset-${side}`, `${sizes[i]}px`));
  };
  window.addEventListener('nebula-screen', apply);
  apply();
}

/** The system bars' icons follow the app's theme. */
export function setScreenTheme(dark) {
  screen()?.dark(dark);
}

/** Android's Back button. `back` resolves what is open and returns false when nothing was. */
export function onBackButton(back) {
  window.__nebulaBack = back;
}

export function printPage(title) {
  if (screen()) screen().print(title || 'Notes');
  else window.print();
}
