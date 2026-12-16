import util from 'node:util';
class P { constructor() { this.x = 1; } get g() { return 2; } } class Q extends Map {}
console.log([1, 'a', null, undefined, true, 5n, -0, Symbol('s')], { a: 1, 'b-c': 'it\'s', f() {}, g: () => {}, h: class K {}, n: { deep: { deeper: { deepest: 1 } } } });
console.log(new P(), new Map([['k', { v: 1 }]]), new Set([1, 'b']), new Q(), /re/g, new Date(0), [], {}, [undefined, , 3], Object.create(null), new Uint8Array(3), [[1, [2, [3, [4]]]]]);
console.log('%s is %d years and %i, %j %o %%', 'Bob', 42.5, 42.9, { a: 1 }, 'x', 'extra', { b: 2 }); console.log('%c styled', 'color: red', '100%'); console.log();
console.log(Array.from({ length: 120 }, (_, i) => i)); console.log({ long: 'x'.repeat(60), other: 'y'.repeat(30), third: [1, 2, 3] }); console.log(['a'.repeat(30), 'b'.repeat(30), 'c'.repeat(30)]);
const loop = { name: 'loop' }; loop.self = loop; console.log(loop); console.log(util.inspect({ a: { b: { c: {} } } }, { depth: 0 }), util.inspect('str'), util.inspect("it's"), util.inspect({ get a() { return 1; }, set b(v) {} }), util.inspect('multi\nline'));
console.log(Promise.resolve(4), new Promise(() => {}), function named() {}, Symbol.iterator, new Error('msg').message, [new Date(NaN)], Object.assign(() => {}, { a: 1 }), [['a', 1], ['b', 2]], { [Symbol('k')]: 1 }, new WeakMap(), [1.5, -2], process.argv0 === undefined);
console.table([{ a: 1, b: 'x' }, { a: 2, c: true }]); console.group('group'); console.log('in\nside'); console.groupEnd(); console.log('out'); console.assert(true); console.error('to stderr');
