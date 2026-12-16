import fs, { readFileSync } from 'node:fs';
import path from 'path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { name, sub } from 'esm-pkg';
import { sub as again } from 'esm-pkg/sub';
import cjs, { add, data } from 'cjs-pkg';
import both from 'both';
import json from './node_modules/cjs-pkg/data.json' with { type: 'json' };
import { count, up, b } from './lib/a.mjs';
console.log(name, sub, again === sub, add(1, 2), cjs.file, data, cjs.self, both, json.n.length);
up(); console.log('live', count, b());
console.log(import.meta.url.startsWith('file:///'), path.basename(import.meta.filename), path.basename(fileURLToPath(import.meta.url)), import.meta.dirname === process.cwd(), readFileSync === fs.readFileSync);
const require = createRequire(import.meta.url); console.log(require('both'), require('cjs-pkg') === cjs, typeof require.resolve('both'));
const late = await import('./lib/b.mjs'); console.log(late.b(), Object.keys(await import('./lib/a.mjs')));
for (const bad of ['./none.mjs', 'no-such-package', 'esm-pkg/hidden']) await import(bad).catch(e => console.log(bad, e.code)); try { require('./none'); } catch (e) { console.log(e.code); }
