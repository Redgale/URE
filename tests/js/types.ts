import type { Stats } from 'node:fs';
import { readFileSync, type PathLike } from 'node:fs';
import { area, type Shape } from './lib/shapes.ts';
interface Named { readonly name: string; tag?: string }
type Keys<T> = { [K in keyof T]-?: T[K] extends string ? K : never }[keyof T];
function pick<T extends Named, K extends keyof T>(v: T, ...keys: K[]): Pick<T, K> { return Object.fromEntries(keys.map(k => [k, v[k]])) as Pick<T, K>; }
class Store<T extends Named> { #all = new Map<string, T>(); static made = 0; constructor() { Store.made++; } add(v: T): this { this.#all.set(v.name, v); return this; } get(n: string): T | undefined { return this.#all.get(n); } get size(): number { return this.#all.size; } }
const s = new Store<Named & { n: number }>().add({ name: 'a', n: 1 }).add({ name: 'b', n: 2, tag: 't' });
const shapes: Shape[] = [{ kind: 'circle', r: 1 }, { kind: 'rect', w: 2, h: 3 }];
const key: Keys<Named> = 'name'; let st: Stats | undefined; const p: PathLike = import.meta.filename;
console.log(pick(s.get('b')!, 'name', 'n'), s.size, Store.made, shapes.map(area).map(x => x.toFixed(2)), key, st, readFileSync(p, 'utf8').includes('interface Named'), (<T,>(x: T): T => x)(5) satisfies number);
