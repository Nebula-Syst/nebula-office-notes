// Writes ink.json, the strokes the native apps must draw as the web app does.
// Run from the root of the repository: node native/core/tests/ink.mjs
import { writeFileSync } from 'node:fs';
import { strokePath, simplify, recognizeShape } from '../../../src/editor/ink.js';

// The same strokes every time.
let seed = 7;
const random = () => ((seed = (seed * 48271) % 2147483647) / 2147483647);
const r = (v) => Math.round(v * 100) / 100;
const along = (n, f, wobble = 0) => Array.from({ length: n }, (_, i) => f(i / (n - 1))).map(([x, y]) => [r(x + (random() - 0.5) * wobble), r(y + (random() - 0.5) * wobble), 0.5]);
const poly = (pts, n) => along(n, (t) => {
  const k = Math.min(pts.length - 2, Math.floor(t * (pts.length - 1)));
  const u = t * (pts.length - 1) - k;
  return [pts[k][0] + (pts[k + 1][0] - pts[k][0]) * u, pts[k][1] + (pts[k + 1][1] - pts[k][1]) * u];
}, 1.5);
const circle = (t) => [200 + 60 * Math.cos(t * 6.283), 200 + 45 * Math.sin(t * 6.283)];
const strokes = [
  [[40, 40, 0.5]],
  [[40, 40, 0.5], [90, 70, 0.5]],
  [[40, 40, 0.5], [41, 40, 0.5], [41.3, 40.2, 0.5]],
  along(30, (t) => [20 + t * 200, 60 + Math.sin(t * 9) * 30]),
  along(60, (t) => [20 + t * 90, 60 + Math.sin(t * 40) * 30], 2),
  along(40, (t) => [20 + t * 200, 60], 3),
  along(50, circle, 2),
  poly([[20, 20], [140, 20], [140, 90], [20, 90], [20, 20]], 70),
  poly([[80, 20], [150, 120], [10, 120], [80, 20]], 70),
  // Back over itself, where the pen turns round.
  poly([[20, 20], [120, 22], [30, 24], [125, 26]], 24),
  along(40, (t) => [20 + t * 160, 200 + t * t * 80]).map((p, i) => [p[0], p[1], r(0.2 + 0.6 * Math.abs(Math.sin(i / 6)))]),
  along(25, (t) => [20 + t * 15, 20 + t * 9], 1),
];
const cases = [];
for (const points of strokes) {
  for (const [width, highlighter] of [[2.5, false], [16, true]]) {
    const item = { id: 'x', type: 'stroke', color: '#1f1f1f', width, highlighter, points };
    const kept = simplify(points);
    const shape = highlighter ? null : recognizeShape(kept);
    const t = (v) => Math.round(v * 10) / 10;
    const done = shape ? { type: 'shape', kind: shape.kind, x1: t(shape.x1), y1: t(shape.y1), x2: t(shape.x2), y2: t(shape.y2) } : { ...item, points: kept };
    cases.push({ item, path: strokePath(item), done });
  }
}
writeFileSync(new URL('ink.json', import.meta.url), JSON.stringify(cases) + '\n');
console.log(cases.map((c) => c.done.kind || 'stroke').join(' '));
