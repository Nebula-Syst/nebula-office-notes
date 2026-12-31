/**
 * Storage backends. The store only talks to this small interface:
 *   readJSON(path) -> object | null      (null when the file does not exist)
 *   writeJSON(path, value)
 *   readBlob(path) -> Blob | null
 *   writeBlob(path, blob)
 *   remove(path)                         (missing files are not an error)
 *   list(dir) -> [{ name, isDir, modified }]
 * and, only where a server can hold published copies:
 *   readURL(path, expiresIn) -> string   (its presence turns on read-only links)
 *
 * Implementations: local-backend.js (the browser's IndexedDB), native-backend.js
 * (files on disk, through the Rust side of the desktop app) and the in-memory
 * one below. A sync service would be one more.
 */

/** In-memory backend for tests and the development sandbox. */
export function memoryBackend(seed = {}) {
  const files = new Map(Object.entries(seed));
  const backend = {
    kind: 'memory',
    files,
    writes: 0,
    delay: 0,
    failNext: 0,
    async tick() {
      if (backend.delay) await new Promise((r) => setTimeout(r, backend.delay));
      if (backend.failNext > 0) {
        backend.failNext--;
        throw new Error('Simulated network failure');
      }
    },
    async readJSON(path) {
      await backend.tick();
      return files.has(path) ? JSON.parse(files.get(path)) : null;
    },
    async writeJSON(path, value) {
      await backend.tick();
      backend.writes++;
      files.set(path, JSON.stringify(value));
    },
    async readBlob(path) {
      await backend.tick();
      return files.has(path) ? files.get(path) : null;
    },
    async writeBlob(path, blob) {
      await backend.tick();
      backend.writes++;
      files.set(path, blob);
    },
    async remove(path) {
      await backend.tick();
      for (const key of [...files.keys()]) if (key === path || key.startsWith(path + '/')) files.delete(key);
    },
    async list(dir) {
      await backend.tick();
      const prefix = dir.endsWith('/') ? dir : dir + '/';
      const names = new Map();
      for (const key of files.keys()) {
        if (!key.startsWith(prefix)) continue;
        const rest = key.slice(prefix.length);
        const [first, ...more] = rest.split('/');
        names.set(first, more.length > 0);
      }
      return [...names].map(([name, isDir]) => ({ name, isDir, modified: Date.now() }));
    },
    async readURL(path) {
      return `memory://${path}`;
    },
  };
  return backend;
}
