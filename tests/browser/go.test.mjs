// Go 1.27.5 with sdk/go/ure.patch (ADR 0052). Needs `cargo xtask build` and `cargo xtask packages go`.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, screen, sh, tempFolder, terminal, until } from './helpers.mjs';

const all = path.join(ROOT, 'target/go/all');
for (const build of Object.keys(BUILDS)) describe(`Go, ${build}`, { timeout: 900000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  const run = async (script, ms = 60000) => { fs.writeFileSync(user('run.sh'), `${script}\n`); const code = await sh(b.page, 'bash run.sh > out 2>&1; echo $?; sync', ms); return [code, fs.readFileSync(user('out'), 'utf8')]; };
  const write = (files) => { for (const [n, t] of Object.entries(files)) { fs.mkdirSync(path.dirname(user(n)), { recursive: true }); fs.writeFileSync(user(n), t); } };
  before(async () => {
    execFileSync('cargo', ['xtask', 'linux-go', 'tests/fixtures/go/all', all], { cwd: ROOT, stdio: 'inherit' });
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 180000);
    fs.copyFileSync(path.join(ROOT, 'dist/go.urepkg'), user('go.urepkg')); await terminal(b.page); assert.match(await sh(b.page, 'pkg install go.urepkg | tail -1; sync', 300000), /^Installed go 1\.27\.5/);
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('a program for Linux, compiled elsewhere, prints the same as there: goroutines, files, programs, signals, network, TLS', async () => {
    fs.mkdirSync(user('all')); fs.copyFileSync(all, user('all/all'));
    const [code, out] = await run('chmod +x all/all; mkdir all/in; cd all/in; ../all one two 2> ../errors', 120000);
    assert.equal(out, fs.readFileSync(path.join(ROOT, 'tests/fixtures/go/all.txt'), 'utf8')); assert.equal(code, '2');
    assert.match(fs.readFileSync(user('all/errors'), 'utf8'), /^panic: the end: file already closed\n\ngoroutine \d+ \[running\]:\nmain\.main\.func\d+\(\)\n/);
  });
  test('go run, build, test, vet, fmt and env', async () => {
    write({ 'one/hello.go': 'package main\n\nimport "fmt"\n\nfunc main() { fmt.Println("hello", 6*7) }\n',
      'two/go.mod': 'module example.com/two\n\ngo 1.27\n', 'two/main.go': 'package main\n\nimport (\n\t"fmt"\n\t"os"\n\n\t"example.com/two/greet"\n)\n\nfunc main() { fmt.Println(greet.To(os.Args[1])) }\n',
      'two/greet/greet.go': 'package greet\n\nfunc To(who string) string { return "greetings, " + who }\n',
      'two/greet/greet_test.go': 'package greet\n\nimport "testing"\n\nfunc TestTo(t *testing.T) {\n\tif g := To("x"); g != "greetings, x" {\n\t\tt.Fatal(g)\n\t}\n}\n\nfunc TestWrong(t *testing.T) { t.Error("on purpose") }\n',
      'three/v.go': 'package main\n\nimport "fmt"\n\nfunc main() { fmt.Printf("%d\\n", "text"); x := 1 }\n', 'three/f.go': 'package main\nfunc  f( ) {}\n' });
    const [, out] = await run('cd one; go run hello.go; cd ../two; go build -o two . && ./two you; go test ./... | sed "s/[0-9.]*s)*$//"; go test -run TestTo ./greet > log; echo $?; cd ../three; gofmt -l .; go vet v.go; echo $?; go env GOOS GOARCH GOROOT CGO_ENABLED; go version', 300000);
    assert.equal(out, `hello 42\ngreetings, you\n?   \texample.com/two\t[no test files]\n--- FAIL: TestWrong (\n    greet_test.go:11: on purpose\nFAIL\nFAIL\texample.com/two/greet\t\nFAIL\n0\nf.go\n# command-line-arguments\n# [command-line-arguments]\nvet: ./v.go:5:43: declared and not used: x\n1\nlinux\nwasm\n/usr/lib/go\n0\ngo version go1.27.5 linux/wasm\n`);
  });
  test('modules: golang.org/x/sys from a local proxy', async () => {
    // What `go mod download` keeps is what a proxy serves.
    const kept = path.join(ROOT, 'target/go/modules'); fs.mkdirSync(kept, { recursive: true });
    execFileSync(path.join(ROOT, execFileSync('sh', ['-c', 'ls -td target/unix/go-cross-* | head -1'], { cwd: ROOT, encoding: 'utf8' }).trim(), 'go/bin/go'), ['mod', 'download', 'golang.org/x/sys@v0.51.0', 'golang.org/x/term@v0.49.0'], { cwd: '/tmp', env: { PATH: process.env.PATH, HOME: '/nonexistent', GOPATH: kept, GOCACHE: path.join(kept, 'cache'), GOFLAGS: '-modcacherw', GOPROXY: 'https://proxy.golang.org' } });
    fs.cpSync(path.join(kept, 'pkg/mod/cache/download'), user('proxy'), { recursive: true });
    write({ 'mod/go.mod': 'module example.com/mod\n\ngo 1.27\n', 'mod/main.go': fs.readFileSync(path.join(ROOT, 'tests/fixtures/go/xsys.go'), 'utf8') });
    const [code, out] = await run('export GOPROXY=file://$HOME/proxy GONOSUMDB=* GONOSUMCHECK=1 GOFLAGS=-mod=mod; cd mod; go mod tidy 2> log; go build -o m . && ./m < /dev/null', 300000);
    assert.equal(out, 'Linux\ntrue true\nfalse inappropriate ioctl for device\n100000 <nil> <nil>\n1 <nil> 1\n'); assert.equal(code, '0');
  });
  test('reading keys does not stop other goroutines, and signals reach the program', async () => {
    write({ 'keys/keys.go': 'package main\n\nimport (\n\t"bufio"\n\t"fmt"\n\t"os"\n\t"os/signal"\n\t"time"\n)\n\nfunc main() {\n\tgo func() {\n\t\tfor i := range 3 {\n\t\t\ttime.Sleep(200 * time.Millisecond)\n\t\t\tfmt.Println("tick", i)\n\t\t}\n\t\tfmt.Println("now type")\n\t}()\n\tc := make(chan os.Signal, 1)\n\tsignal.Notify(c, os.Interrupt)\n\tline, _ := bufio.NewReader(os.Stdin).ReadString(\'\\n\')\n\tfmt.Printf("read %q\\n", line)\n\tfmt.Println("got", <-c)\n}\n' });
    await sh(b.page, 'clear; go build -o k keys/keys.go; echo $?', 120000); await b.page.keyboard.type('./k\n');
    await until(async () => /tick 2\nnow type/.test(await screen(b.page)), 'the ticks before any key', 20000); await b.page.keyboard.type('abc\n');
    await until(async () => /read "abc\\n"/.test(await screen(b.page)), 'the line'); await b.page.keyboard.press('Control+c'); await until(async () => /got interrupt/.test(await screen(b.page)), 'the signal');
  });
});
