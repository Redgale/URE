import { kernelProfile } from './_prof.mjs';
import fs from 'node:fs'; import path from 'node:path'; import { execFileSync } from 'node:child_process';
import { boot, tempFolder, terminal, sh, screen } from './helpers.mjs';
const build = process.argv[2], folder = tempFolder(), b = await boot({ build, folder });
const o = path.join(folder, 'opt/clang'); fs.mkdirSync(o + '/bin', { recursive: true });
fs.copyFileSync('/tmp/claude-1000/s/804783649706/scratchpad/dl/yc/package/gen/llvm.core.wasm', o + '/bin/llvm.wasm'); execFileSync('tar', ['xf', '/tmp/claude-1000/s/804783649706/scratchpad/dl/yc/package/gen/llvm-resources.tar', '-C', path.join(folder, 'usr')]);
for (const t of ['clang', 'clang++', 'wasm-ld', 'nm']) fs.writeFileSync(o + '/bin/' + t, '#!ure-applet /opt/clang/bin/llvm.wasm\n');
fs.writeFileSync(path.join(folder, 'home/user/t.cc'), '#include <iostream>\nint main(){ std::cout << "hi from c++\\n"; }\n');
fs.writeFileSync(path.join(folder, 'home/user/t.c'), '#include <stdio.h>\nint main(void){ printf("hi from c\\n"); }\n');
await b.page.setViewportSize({ width: 1800, height: 1000 }); await terminal(b.page); await b.page.keyboard.press('Alt+Shift+ArrowUp'); await b.page.waitForTimeout(300);
for (let c of process.argv.slice(3)) { const t = Date.now(); let r; const go = async () => { try { await b.page.keyboard.type('clear\n' ); await b.page.waitForTimeout(300); await b.page.keyboard.type(c + '\n'); const end = Date.now() + 90000; for (;;) { await b.page.waitForTimeout(50); const l = (await screen(b.page)).trimEnd().split('\n'); if (l.length > 1 && /^\S+ \$\s*$/.test(l.at(-1))) { r = l.slice(1, -1).join('\n'); break; } if (Date.now() > end) throw new Error('timeout ' + await screen(b.page)); } } catch (e) { r = String(e); } }; if (process.env.PROF && c.startsWith('!')) { c = c.slice(1); await kernelProfile(b.page, go); } else await go(); console.log('$ ' + c + '\n' + r + '\n  [' + (Date.now() - t) + ' ms]'); }
console.log(b.errors); await b.close(); fs.rmSync(folder, { recursive: true });
