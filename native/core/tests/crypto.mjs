// Makes crypto.json with the original's code: node crypto.mjs > crypto.json
import { createLock, sealJSON } from '../../../src/data/crypto.js';
const { lock, key } = await createLock('contraseña');
console.log(JSON.stringify({ lock, sealed: await sealJSON(key, { id: 'p1', title: 'ñ' }) }));
