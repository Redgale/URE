// The texts of errors and their stacks. What this prints must be the same in URE as with Node on Linux.
const say = console.log, first = (e, n = 3) => say(e.stack.split('\n').slice(0, n + 1).join('\n').replaceAll(__dirname, ''));

class A {
  m() { return new Error('m'); } static s() { return new Error('s'); } get g() { return new Error('g'); } #p() { return new Error('p'); } q() { return this.#p(); }
  async a() { await 1; throw new Error('a'); }
}
const o = { f() { return new Error('f'); }, h: function () { return new Error('h'); }, k: () => new Error('k'), other: A.prototype.m };
for (const e of [new A().m(), A.s(), new A().g, new A().q(), o.f(), o.h(), o.k(), o.other(), [1].map(() => new Error('map'))[0], (function () { return new Error('anon'); })()]) first(e);
first((function named() { return new Error('named'); }).call(5)); first((function () { 'use strict'; return new Error('strict'); }).call('x')); first(Reflect.apply(function r() { return new Error('r'); }, o, []));
first(new (class B { constructor() { this.e = new Error('b'); } })().e); new Map([[1, 1]]).forEach(function v() { first(new Error('v'), 2); }); Object.create(null, { z: { value() { first(new Error('z'), 1); } } }).z();
const usual = Error.prepareStackTrace;
Error.prepareStackTrace = (e, s) => s.slice(0, 2).map(c => [c.getTypeName(), c.getFunctionName(), c.getMethodName(), c.isToplevel(), c.isConstructor(), typeof c.getThis(), c.isNative(), c.isEval()].join());
say(new A().m().stack, o.other().stack, A.s().stack.slice(0, 1), (() => new Error('x'))().stack.slice(0, 1)); Error.prepareStackTrace = usual;

// What is said, and in which line and column.
const t = f => { try { f(); say('nothing'); } catch (e) { say(e.stack.split('\n').filter(l => /^\w*Error|^ +(\||-|at .*errors.cjs)/.test(l)).slice(0, /JSON/.test(e.message) ? 7 : 2).join('\n').replaceAll(__dirname, '')); } }, m = f => { try { f(); say('nothing'); } catch (e) { say(e.name, e.message); } };
const p = { a: { b: () => { throw new Error('x'); } }, list: [() => { throw 1; }], u: undefined, n: null, x: () => { }, get g() { throw new Error('g'); }, [Symbol.iterator]: 5 };
t(() => (0, p.a.b)());
t(() => p.u());
t(() => p.n.x);
t(() => p.u.x.y);
t(() => [...p]);
t(() => { Object.freeze(p.a); (() => { 'use strict'; p.a.z = 1; })(); });
t(() => 1n + 1);
t(() => 'a' in 'b');
t(() => ({}) instanceof 5);
t(() => { const { a, b } = p.u; });
t(() => { const { a } = p.x(); });
t(() => { const c = 1; c = 2; });
t(() => { 'use strict'; ({ get a() { return 1; } }).a = 2; });
t(() => { 'use strict'; none = 2; });
t(() => { try { null.x; } finally { say('finally'); } });

class P { #x = 1; #y() { } static get(o) { return o.#x; } static set(o) { o.#x = 1; } static call(o) { o.#y(); } static has(o) { return #x in o; } }
for (const f of [() => P.get({}), () => P.set({}), () => P.call({}), () => P.has(1),
() => { const { a } = null; }, () => { const { a: { b } } = {}; }, () => { (({ a }) => a)(); }, () => { const { } = undefined; }, () => { const { ...r } = p.u; }, () => { let a; ({ a } = undefined); }, () => { const { [p.u]: q } = null; }, () => { const { a } = p.x(1).x; }, () => { const { a } = p.list[1]; },
() => { const [a] = undefined; }, () => { const [a] = p.u; }, () => { (([a]) => a)(); }, () => { (([a]) => a)(5); }, () => { const [a] = {}; }, () => { const [a] = p.x(); }, () => [...undefined], () => Math.max(...5), () => { for (const a of { b: 1 }); }, () => { for (const a of p.none); }, () => new Set(5), () => new Map([1]), () => Object.fromEntries([1]),
() => { const c = {}; c.c = c; JSON.stringify(c); }, () => { const c = { a: [] }; c.a.push(1, c); JSON.stringify({ q: c }); }, () => { const c = { a: { b: { c: { d: { e: {} } } } } }; c.a.b.c.d.e.f = c; JSON.stringify(c); }, () => { class K { } const k = new K(), n = Object.create(null); k.n = n; n[''] = k; JSON.stringify([k]); },
() => Object.keys(), () => Object.create(1), () => Object.defineProperty(1, 'a', {}), () => Object.defineProperty({}, 'a', 1), () => Object.getPrototypeOf(undefined), () => Reflect.ownKeys(1), () => Reflect.get(1, 'a'), () => new Proxy({}, 1), () => new WeakSet().add(1), () => new WeakRef(1),
() => Map.prototype.get.call({}, 1), () => Set.prototype.has.call(1), () => new Set([1]).union(1), () => Date.prototype.getTime.call({}), () => RegExp.prototype.exec.call({}, ''), () => Number.prototype.toString.call(''), () => Symbol.prototype.toString.call(1), () => Function.prototype.toString.call(1), () => String.prototype.trim.call(undefined), () => Promise.prototype.then.call(1), () => Promise.resolve.call(1),
() => (5).toString(99), () => (5).toFixed(200), () => (5).toPrecision(200), () => (5).toExponential(200), () => 'a'.matchAll(/a/), () => 'a'.replaceAll(/a/, ''), () => RegExp('a', 'zz'), () => [].reduce((a, b) => a), () => [1].map(5), () => Symbol.keyFor(1),
() => new Promise(), () => Promise(), () => Map(), () => new Symbol(), () => new p.u(), () => { class F extends 5 { } }, () => new Array(1.5), () => new ArrayBuffer(-1), () => new Uint8Array(-1), () => new Uint16Array(new ArrayBuffer(3)), () => new Uint16Array(new ArrayBuffer(4), 1), () => new Uint8Array(new ArrayBuffer(4), 9), () => new DataView(new ArrayBuffer(1), 2),
() => BigInt(1.5), () => 2n ** -1n, () => Math.max(...new Array(1e6).fill(3)), () => { const g = (function* () { g.next(); })(); g.next(); }, () => { 'use strict'; delete Object.prototype; }, () => { 'use strict'; 'abc'.length = 1; }, () => { 'use strict'; 'abc'.foo = 1; }, () => { 'use strict'; new URL('http://a/').origin = 2; }, () => { 'use strict'; (function () { arguments.callee; })(); }]) m(f);

// What the last regular expression matched.
/(b)(x)?/.exec('abc'); say([RegExp.$1, RegExp.$2, RegExp.$9, RegExp.$_, RegExp['$&'], RegExp['$+'], RegExp['$`'], RegExp.rightContext]); RegExp.input = 5; RegExp.$1 = 'q'; say(RegExp.$_, RegExp.$1);
'q1w2'.replace(/(\d)/g, '$1$1'); say(RegExp.$1, RegExp.lastMatch, RegExp.leftContext); 'a-b-c'.split(/-/); /q/.test('zz'); say(RegExp.lastMatch, RegExp.leftContext, /(.)(.)(.)(.)(.)(.)(.)(.)(.)(.)(.)/.test('abcdefghijk'), RegExp.$9, RegExp.lastParen);

// Many arguments, a proxy that was revoked, memory that moves, a class without its prototype.
say(Math.max(...new Array(120000).fill(3)), Math.max.apply(null, new Array(70000).fill(4))); const r = Proxy.revocable({}, {}); r.revoke(); say(r.proxy);
const b = new ArrayBuffer(16), grown = new Uint8Array(b).fill(7) && b.transfer(20); say(b.detached, grown); class Foo { } const foo = new Foo(); Object.setPrototypeOf(foo, null); say(foo);

// Text that became code is known by where that happened; columns count characters, not bytes.
t(() => eval('(function f() { throw new Error("b"); })()')); t(() => (0, eval)('throw new Error("c")')); t(() => new Function('throw new Error("d")')()); t(function nm() { eval('null.x'); }); t(() => { const ä = { ö: null }; '😀'; ä.ö.x; });
try { require('assert')('ä' === '😀'); } catch (e) { say(e.message); }

// Contexts: what they have, code from text only where it is allowed, objects as scopes.
const vm = require('vm'); say(vm.runInNewContext('[typeof queueMicrotask, typeof InternalError, typeof performance, typeof console.log, String(console), eval("1+1") + new Function("return 2")()]').join());
for (const f of [() => vm.runInNewContext('eval("1")', {}, { contextCodeGeneration: { strings: false } }), () => vm.compileFunction('});\n\n(function() {'), () => vm.compileFunction('return a + ä;', ['ä'], { contextExtensions: [{ a: 1 }, { a: 5 }] })(4)]) try { say(f()); } catch (e) { say(e.name, e.message); }
say(['Headers', 'TextEncoder', 'structuredClone', 'fetch'].map(n => 'value' in Object.getOwnPropertyDescriptor(globalThis, n)).join(), 'fileName' in Function.prototype, 5n.toString());

(async () => {
  const w = { async d() { await new A().a(); } }; await w.d().catch(e => first(e, 4)); await (async () => { await w.d(); })().catch(e => first(e, 4)); await require('fs/promises').access('/none').catch(e => first(e, 3));
  setTimeout(() => { first(new Error('timer')); process.nextTick(function tick() { first(new Error('tick'), 2); process.on('exit', () => { try { throw { thrown: 1 }; } finally { say('last'); } }); }); });
})();
