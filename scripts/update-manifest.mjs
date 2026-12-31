// Writes latest.json, which installed apps read to find out about a release.
// Usage: node scripts/update-manifest.mjs <folder with the installers> <tag>
import fs from 'node:fs';
import path from 'node:path';

const [dir, tag] = process.argv.slice(2);
const base = process.env.UPDATE_BASE_URL || `https://github.com/${process.env.GITHUB_REPOSITORY}/releases/download/${tag}`;
const entry = (file) => ({ url: `${base}/${file}`, signature: fs.readFileSync(path.join(dir, `${file}.sig`), 'utf8').trim() });
const mac = entry('nebula-office-notes-macos-universal.app.tar.gz');

fs.writeFileSync(path.join(dir, 'latest.json'), JSON.stringify({
  version: tag.replace(/^v/, ''),
  pub_date: new Date().toISOString(),
  platforms: {
    'windows-x86_64': entry('nebula-office-notes-windows-x64-setup.exe'),
    'darwin-aarch64': mac,
    'darwin-x86_64': mac,
    // Only the AppImage: a .deb needs the administrator's password to install.
    'linux-x86_64-appimage': entry('nebula-office-notes-linux-x64.AppImage'),
  },
}, null, 2));
