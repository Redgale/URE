// Wrong programs, and modules that do not fit together. What this prints must be the same in URE as with Node on Linux.
const fs = require('fs'), os = require('os'), path = require('path'), vm = require('vm'), cp = require('child_process');
const wrong = [
"f(", "{", "`abc", "`a${", "'abc", "\"a", "/a", "let a = 1; let a = 2;", "let a; var a;", "var a; let a;", "const a;", "for (const a;;) ;", "let let = 1;", "const let = 1;", "'use strict'; let static = 1;",
"'use strict'; var let = 1;", "'use strict'; yield = 1;", "var enum = 1;", "var class = 1;", "var a b;", "a b", "a 1", "a 'x'", "1 a", "1a", "3in []", "@", "a # b", "#", "({a:1, b", "({a b})", "({a:1 b:2})", "({a: 1} = 1)",
"[1] = 1", "1++", "--1", "'use strict'; arguments++", "'use strict'; var eval", "function f(a, [a]) {}", "function f(a = 1) { 'use strict' }", "function f(...a, b) {}", "function f(...a = 1) {}", "a => {} ()", "a => {}.x",
"a\n=> 1", "() ", "() + 1", "(a, )", "(", ")", "]", "}", "if", "if (a", "if (a) let b", "if (a) const b = 1", "if (a) class B {}", "'use strict'; if (a) function f() {}", "while (a) function f() {}",
"while (a) async function f() {}", "else", "while (1) let a", "do a", "do a while", "for (;;", "for (let a of b, c) ;", "for (async of b) ;", "for (let of b) ;", "for (1 of b) ;", "for await (a of b) ;", "for (a b)", "break a",
"a: continue a", "a: while (1) continue b", "a: a: ;", "return", "switch (a) { b }", "switch (a) { case 1: let b; case 2: let b; }", "try {} catch", "try {} catch (a, b) {}", "try {} catch (a) { let a }",
"try {} catch ([a, a]) { }", "throw", "'use strict'; with (a) {}", "'use strict'; delete a", "'use strict'; if (a) { delete a; }", "function", "function f( {}", "function f() {", "function* f(a = yield) {}",
"async function f(a = await 1) {}", "async function f() { var await }", "await 1", "function f() { await 1 }", "() => { for await (a of b) ; }", "async () => { await }", "class", "class {}", "class A", "class A { a b }",
"class A { get constructor() {} }", "class A { async constructor() {} }", "class A { *constructor() {} }", "class A { constructor = 1 }", "class A { static prototype() {} }", "class A { static prototype = 1 }",
"class A { #constructor }", "class A { #a; #a }", "class A { #a; b() { delete this.#a } }", "class A { constructor() { super() } }", "class A extends B { b() { super() } }", "class A extends B { constructor() { super } }",
"class A extends B { b() { super.#a } }", "class A { a = arguments }", "class A { static { return } }", "class A extends {}", "super()", "super.a", "function f() { super.a }", "({a: function() { super.a }})", "new.target",
"new.targe", "import", "import a from 'b'", "import { a } from 'b'", "import.meta", "import(a, b, c)", "export default 1", "export const a = 1", "a ?? b || c", "a || b ?? c", "a ? b", "a ? b :", "a..b", "a.", "a.1", "a[", "a[]",
"[1, 2", "var", "var 1", "let 1", "const 1", "let a =", "let a = ;", "var a = 1,", "debugger a", ";;;)", "<!-- a", "<div></div>", "{ \"a\": 1, \"b\": 2 }", "a: let b", "a => { return ", "x = { a, b, , c }", "f(a, , b)", "f(...)",
"[...]", "new", "void", "typeof", "a +", "a &&", "!", "interface A {}", "type A = 1", "let a: number = 1", "function f(a: number) {}", "enum A {}", "import type { A } from 'a'", "public class A {}", "def f(): pass",
"let a = 1;; let b = a +* 1"
];
for (const text of wrong) {   // the message, its line, and what is marked under it
  let said = 'fine'; try { new vm.Script(text, { filename: 'x.js' }); } catch (e) { const k = e.stack.split('\n'), at = k.findIndex(l => /^ *\^+$/.test(l)); said = `${e.name}: ${e.message} | ${k[0]} ${at < 0 ? '-' : `${k[at].indexOf('^')}+${k[at].trim().length}`}`; }
  console.log(JSON.stringify(text), said);
}

const d = fs.mkdtempSync(path.join(os.tmpdir(), 'esm-')); process.chdir(d);
fs.writeFileSync('m.mjs', 'export const a = 1; export default 2'); fs.writeFileSync('c.cjs', 'module.exports = { x: 1 }'); fs.writeFileSync('s1.mjs', 'export const z = 1'); fs.writeFileSync('s2.mjs', 'export const z = 2'); fs.writeFileSync('s.mjs', "export * from './s1.mjs'; export * from './s2.mjs'"); fs.writeFileSync('r.mjs', "export { a } from './m.mjs';\nexport {\n  q as w } from './m.mjs'");
for (const [n, t] of [['.mjs', "import { b } from './m.mjs'"], ['.mjs', "import { y } from './c.cjs'"], ['.mjs', "import { a,\n  b as c } from './m.mjs'"], ['.mjs', "import d from './s1.mjs'"], ['.mjs', "import { z } from './s.mjs'"], ['.mjs', "import { nope } from 'fs'"],
['.js', "import { a } from './m.mjs'; console.log(a)"], ['.js', "import m from './m.mjs'; console.log(m)"], ['.js', "const x = await 5; console.log(x)"], ['.js', "import './m.mjs'; console.log(typeof require)"], ['.js', "export const q = 1; console.log(typeof require)"], ['.js', "console.log(import.meta.filename.length > 3)"], ['.js', "await import('./m.mjs').then(m => console.log(m.a))"], ['.js', "for await (const x of [1]) console.log(x)"], ['.js', "const require = 1; await 1; console.log(require)"], ['.js', "import a from './m.mjs'; let b = ;"],
['.mjs', "await import('./m.mjs').then(m => { m.a = 5 })"], ['.mjs', "import('./r.mjs').catch(e => console.log(e.message))"], ['.mjs', "import { a } from './m.mjs'; let a = 1"], ['.mjs', "export { u }"], ['.mjs', "return 5"], ['.cjs', "import x from 'fs'"]]) {
  const f = 'f' + n; fs.writeFileSync(f, t); const r = cp.spawnSync(process.execPath, [f], { encoding: 'utf8' }); fs.unlinkSync(f); console.log(JSON.stringify(t), r.stdout + r.stderr.replaceAll(d, '').replace(/\(node:\d+\)/g, '(node)').split('\n').filter(l => !/^    at .*node:/.test(l)).join('\n')); }
fs.rmSync(d, { recursive: true });
