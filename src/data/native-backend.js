import { invoke } from '@tauri-apps/api/core';
import { extMime } from './store.js';

/**
 * Notebooks as plain files in the app's data folder, read and written by the
 * Rust side (crates/nebula-storage). Bytes cross as raw requests, not JSON:
 * the path goes in a header.
 */
const raw = (command, path, bytes) => invoke(command, bytes, { headers: { path: encodeURIComponent(path) } });

export function nativeBackend() {
  const read = (path) => invoke('storage_read', { path });
  return {
    kind: 'native',
    async readJSON(path) {
      const bytes = await read(path);
      return bytes.byteLength ? JSON.parse(new TextDecoder().decode(bytes)) : null;
    },
    async writeJSON(path, value) {
      await raw('storage_write', path, new TextEncoder().encode(JSON.stringify(value)));
    },
    async readBlob(path) {
      if (!(await invoke('storage_exists', { path }))) return null;
      // Files on disk carry no type: it comes from the asset's extension.
      return new Blob([await read(path)], { type: extMime(path.split('.').pop()) || '' });
    },
    async writeBlob(path, blob) {
      await raw('storage_write', path, new Uint8Array(await blob.arrayBuffer()));
    },
    async remove(path) {
      await invoke('storage_remove', { path });
    },
    async list(dir) {
      return invoke('storage_list', { dir });
    },
  };
}
