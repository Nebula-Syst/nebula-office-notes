// Writes core/src/icons_data.rs from the icons of Nebula Office Notes, so both
// apps draw the same ones. Needs that app's folder, with its node_modules:
//
//   node native/tools/icons.mjs <folder of nebula-office-notes>

import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const notes = resolve(process.argv[2] ?? '.');
const here = dirname(fileURLToPath(import.meta.url));
const { JSDOM } = createRequire(join(notes, 'package.json'))('jsdom');
globalThis.document = new JSDOM('').window.document;

const at = (path) => pathToFileURL(join(notes, path)).href;
const { GLASS_ICONS } = await import(at('src/lib/glass-icons.js'));
const { icon } = await import(at('src/lib/icons.js'));

const names = [...readFileSync(join(notes, 'src/lib/icons.js'), 'utf8').match(/const ICONS = \{([^]*?)\n\};/)[1].matchAll(/(\w+): \w+/g)].map((m) => m[1]);
const line = names.map((name) => [name, icon(name, 24, 1, { plain: true }).innerHTML]);
const glass = Object.entries(GLASS_ICONS);

const css = readFileSync(join(notes, 'src/styles/icons.css'), 'utf8');
const tokens = (from) => {
  const body = css.slice(css.indexOf(from)).match(/\{([^]*?)\}/)[1];
  return [...body.matchAll(/--ico-([\w-]+): (#\w+)/g)].map((m) => [m[1], m[2]]);
};
const light = tokens(':root {');
const dark = tokens(':root[data-theme-resolved="dark"]');

const table = (name, list) => `pub const ${name}: &[(&str, &str)] = &[\n${[...list].sort((a, b) => (a[0] < b[0] ? -1 : 1)).map(([k, v]) => `    (${JSON.stringify(k)}, r##"${v}"##),\n`).join('')}];\n`;
writeFileSync(
  join(here, '../core/src/icons_data.rs'),
  `//! Made by native/tools/icons.mjs: do not edit by hand.\n//! Line icons are Lucide's (ISC); letters in the others come from Open Sans and Caladea (Apache-2.0).\n\n${table('LINE', line)}\n${table('GLASS', glass)}\n${table('LIGHT', light)}\n${table('DARK', dark)}`,
);
console.log(`${line.length} line icons, ${glass.length} glass icons, ${light.length} + ${dark.length} colors`);
