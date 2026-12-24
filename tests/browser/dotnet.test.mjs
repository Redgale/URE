// .NET 10.0.16 with sdk/dotnet/ure.patch (ADR 0053). Needs `cargo xtask build` and `cargo xtask packages dotnet`.
// The .txt files beside the fixtures are what Microsoft's .NET 10.0.16 for linux-x64 prints with LANG=en_US.UTF-8.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, sh, tempFolder, terminal, until } from './helpers.mjs';

const read = n => fs.readFileSync(path.join(ROOT, 'tests/fixtures/dotnet', n), 'utf8');
for (const build of Object.keys(BUILDS)) describe(`.NET, ${build}`, { timeout: 1200000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  const run = async (script, ms = 180000) => { fs.writeFileSync(user('run.sh'), `export LANG=en_US.UTF-8 DOTNET_NOLOGO=1 DOTNET_CLI_TELEMETRY_OPTOUT=1\n${script}\n`); const code = await sh(b.page, 'bash run.sh > out 2>&1; echo $?; sync', ms); return [code, fs.readFileSync(user('out'), 'utf8')]; };
  const write = (files) => { for (const [n, t] of Object.entries(files)) { fs.mkdirSync(path.dirname(user(n)), { recursive: true }); fs.writeFileSync(user(n), t); } };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 120000);
    fs.copyFileSync(path.join(ROOT, 'dist/dotnet.urepkg'), user('dotnet.urepkg')); await terminal(b.page); assert.match(await sh(b.page, 'pkg install dotnet.urepkg | tail -1; sync', 400000), /^Installed dotnet 10\.0\.405/);
    // There is no network here: packages come from a folder alone.
    write({ 'nuget.config': '<configuration><packageSources><clear /><add key="here" value="feed" /></packageSources></configuration>\n' }); fs.mkdirSync(user('feed'));
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('a program built here prints the same as on Linux: threads, tasks, files, processes, sockets, cryptography, reflection', async () => {
    write({ 'tour.cs': read('tour.cs') });
    const [code, out] = await run('mkdir tour; cd tour; dotnet new console > /dev/null; cat ../tour.cs > Program.cs; dotnet build -nowarn:CS8603 | grep -E "error|Warn|Error"; bin/Debug/net10.0/tour');
    assert.equal(out, `    0 Warning(s)\n    0 Error(s)\n${read('tour.txt')}`); assert.equal(code, '0');
  });
  test('languages, calendars, sorting and time zones are those of Linux', async () => {
    write({ 'cultures.cs': read('cultures.cs') });
    const [code, out] = await run('mkdir cultures; cd cultures; dotnet new console > /dev/null; cat ../cultures.cs > Program.cs; dotnet run'); assert.equal(out, read('cultures.txt')); assert.equal(code, '0');
  });
  test('a library as a package, and a program in F# that uses it', async () => {
    write({ 'greet/Greet.cs': 'namespace Greet; public static class Hello { public static string To(string who) => $"hello, {who}"; }\n' });
    const [code, out] = await run('cd greet; dotnet new classlib > /dev/null; rm Class1.cs; dotnet pack -o ../feed 2>&1 | grep -c Successfully; cd ..; mkdir f; cd f; dotnet new console -lang F# > /dev/null; dotnet add package greet 2>&1 | grep -c "added to file"; echo \'printfn "%s" (Greet.Hello.To "F#")\' > Program.fs; dotnet run');
    assert.equal(out, '1\n1\nhello, F#\n'); assert.equal(code, '0');
  });
  test('a web server with ASP.NET Core, and errors of the compiler', async () => {
    write({ 'wrong.cs': 'int x = "text";\n',
      'ask.cs': 'using System.Net.Http;\nusing var c = new HttpClient();\nfor (int i = 0; ; i++) try { Console.WriteLine(await c.GetStringAsync("http://localhost:5055/")); break; } catch (HttpRequestException) when (i < 200) { await Task.Delay(100); }\n' });
    const [code, out] = await run(`mkdir web ask wrong
(cd web; dotnet new web > /dev/null; dotnet build | grep Error)
(cd ask; dotnet new console > /dev/null; cat ../ask.cs > Program.cs; dotnet build | grep Error)
web/bin/Debug/net10.0/web --urls http://localhost:5055 > web.log & server=$!
ask/bin/Debug/net10.0/ask; kill $server; wait $server; echo "ended with $?"
cd wrong; dotnet new console > /dev/null; cat ../wrong.cs > Program.cs; dotnet build | grep -o "Program.cs([0-9,]*): error CS[0-9]*" | sort -u`);
    assert.equal(out, '    0 Error(s)\n    0 Error(s)\nHello World!\nended with 0\nProgram.cs(1,9): error CS0029\n'); assert.equal(code, '0');
  });
});
