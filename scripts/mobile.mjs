// Adds what this app needs to the mobile projects that Tauri generates.
// Usage, after `npx tauri android init` or `npx tauri ios init`: node scripts/mobile.mjs <android|ios>
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const platform = process.argv[2];
if (!['android', 'ios'].includes(platform)) throw new Error('Usage: node scripts/mobile.mjs <android|ios>');

if (platform === 'android') {
  const main = 'src-tauri/gen/android/app/src/main';
  fs.copyFileSync('scripts/android/MainActivity.kt', `${main}/java/com/nebulasyst/office/notes/MainActivity.kt`);

  // Audio and video recordings. Devices without a camera or a microphone can install the app too.
  const added = `
    <uses-permission android:name="android.permission.RECORD_AUDIO" />
    <uses-permission android:name="android.permission.MODIFY_AUDIO_SETTINGS" />
    <uses-permission android:name="android.permission.CAMERA" />
    <uses-feature android:name="android.hardware.camera" android:required="false" />
    <uses-feature android:name="android.hardware.microphone" android:required="false" />`;
  const file = `${main}/AndroidManifest.xml`;
  const manifest = fs.readFileSync(file, 'utf8');
  if (!manifest.includes('RECORD_AUDIO')) {
    const internet = '<uses-permission android:name="android.permission.INTERNET" />';
    if (!manifest.includes(internet)) throw new Error('AndroidManifest.xml is not the one this script knows');
    fs.writeFileSync(file, manifest.replace(internet, internet + added));
  }
}

// Made apart and copied, so that the desktop icons in src-tauri/icons stay as they are.
const icons = fs.mkdtempSync(path.join(os.tmpdir(), 'notes-icons-'));
execFileSync(process.execPath, ['node_modules/@tauri-apps/cli/tauri.js', 'icon', 'src-tauri/icons/mobile/icons.json', '-o', icons], { stdio: 'pipe' });
fs.cpSync(
  path.join(icons, platform),
  platform === 'android' ? 'src-tauri/gen/android/app/src/main/res' : 'src-tauri/gen/apple/Assets.xcassets/AppIcon.appiconset',
  { recursive: true },
);
fs.rmSync(icons, { recursive: true });
