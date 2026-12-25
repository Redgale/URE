// The package `curl`, and libraries that programs are compiled with: zlib (built in), libcurl and OpenSSL. Needs `cargo xtask build` and `cargo xtask packages curl`.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import https from 'node:https';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { ROOT, boot, screen, sh, tempFolder, terminal, until } from './helpers.mjs';
import { certificate, wisp } from './wisp.mjs';

for (const build of ['st', 'mt']) describe(`curl, ${build}`, { timeout: 300000 }, () => {
  let b, folder, web, server;
  const user = (...p) => path.join(folder, 'home/user', ...p);
  const script = async (text, ms = 120000) => { fs.writeFileSync(user('run.sh'), text); await sh(b.page, 'cd; bash run.sh > said 2>&1; sync', ms); return fs.readFileSync(user('said'), 'utf8'); };
  before(async () => {
    const { ca, key, cert } = certificate('files.test');
    web = https.createServer({ key, cert }, (q, r) => {
      if (q.method === 'POST') { let t = ''; q.on('data', d => t += d).on('end', () => r.end(`got ${t}\n`)); } else if (q.url === '/hello') r.end('hello\n'); else if (q.url === '/moved') r.writeHead(302, { location: '/hello' }).end(); else r.writeHead(404).end('nothing\n');
    });
    web.on('tlsClientError', () => {}); await new Promise(ok => web.listen(0, '127.0.0.1', ok));
    server = await wisp({ tcp: { '192.0.2.3:443': web.address().port }, names: { 'files.test': '192.0.2.3' } });
    folder = tempFolder(); b = await boot({ build, folder, packages: true, online: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 120000);
    fs.writeFileSync(path.join(folder, 'etc/wisp.conf'), `${server.url}\n`); fs.writeFileSync(user('ca.pem'), ca); fs.copyFileSync(path.join(ROOT, 'dist/curl.urepkg'), user('curl.urepkg'));
    await terminal(b.page);
  });
  after(async () => { await b?.close(); server?.close(); web?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0).filter(e => !e.includes('WebSocket connection to')), [], 'the page reported no errors'));

  test('a program is compiled with zlib, which is built in', async () => {
    fs.writeFileSync(user('z.c'), '#include <stdio.h>\n#include <string.h>\n#include <zlib.h>\nint main(void) {\n  unsigned char in[1000], out[1000], back[1000]; uLongf n = sizeof out, m = sizeof back;\n  memset(in, 7, sizeof in);\n  if (compress(out, &n, in, sizeof in) || uncompress(back, &m, out, n)) return 1;\n  printf("%d %d %d\\n", n < 50, m == 1000, memcmp(in, back, 1000)); return strcmp(zlibVersion(), ZLIB_VERSION);\n}\n');
    assert.equal(await script('cc z.c $(pkg-config --cflags --libs zlib) -o z && ./z; echo $?'), '1 1 0\n0\n');
  });
  test('curl downloads, sends, follows, and refuses whom it does not trust', async () => {
    assert.equal(await script('pkg install curl.urepkg > /dev/null; echo $?\ncurl -sS https://files.test/hello; echo $?\nexport CURL_CA_BUNDLE=~/ca.pem\ncurl -sS https://files.test/hello\ncurl -sSL -w "%{http_code} %{num_redirects}\\n" https://files.test/moved\ncurl -sS -d a=1 https://files.test/\ncurl -fsS https://files.test/none; echo $?\ncurl -sS -o kept https://files.test/hello; cat kept\n').then(s => s.replace(/^More details here:[^]*?(?=60$)/m, '')),
      '0\ncurl: (60) SSL certificate problem: unable to get local issuer certificate\n60\nhello\nhello\n200 1\ngot a=1\ncurl: (22) The requested URL returned error: 404\n22\nhello\n');
  });
  test('programs are compiled with libcurl and OpenSSL', async () => {
    fs.writeFileSync(user('get.c'), '#include <curl/curl.h>\n#include <stdio.h>\nint main(int n, char **v) {\n  CURL *c = curl_easy_init(); curl_easy_setopt(c, CURLOPT_URL, v[1]); curl_easy_setopt(c, CURLOPT_CAINFO, v[2]);\n  CURLcode r = curl_easy_perform(c); long code = 0; curl_easy_getinfo(c, CURLINFO_RESPONSE_CODE, &code); printf("%d %ld\\n", r, code); curl_easy_cleanup(c); return 0;\n}\n');
    fs.writeFileSync(user('sum.c'), '#include <openssl/evp.h>\n#include <stdio.h>\nint main(void) { unsigned char d[32]; unsigned n; EVP_Digest("abc", 3, d, &n, EVP_sha256(), NULL); for (unsigned i = 0; i < n; i++) printf("%02x", d[i]); puts(""); }\n');
    assert.equal(await script('cc get.c $(pkg-config --cflags --libs libcurl) -o get && ./get https://files.test/hello ca.pem\ncc sum.c $(pkg-config --cflags --libs libcrypto) -o sum && ./sum\ncc get.c $(curl-config --cflags --static-libs) -o get2 && ./get2 https://files.test/hello ca.pem\n'), 'hello\n0 200\nba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\nhello\n0 200\n');
  });
  test('openssl makes keys and certificates, signs, encrypts, and connects', async () => {
    assert.equal(await script(`openssl version | cut -d' ' -f1,2; printf abc | openssl dgst -sha256 -r
openssl req -x509 -newkey rsa:2048 -nodes -keyout k.pem -out c.pem -days 9 -subj /CN=ure.test 2>/dev/null; openssl x509 -in c.pem -noout -subject; openssl verify -CAfile c.pem c.pem; stat -c %a k.pem
openssl pkeyutl -sign -inkey k.pem -rawin -digest sha256 -in run.sh -out s && openssl pkeyutl -verify -certin -inkey c.pem -rawin -digest sha256 -in run.sh -sigfile s
echo hidden | openssl enc -aes-256-cbc -pbkdf2 -pass pass:x -a -out e && openssl enc -d -aes-256-cbc -pbkdf2 -pass pass:x -a -in e; openssl enc -d -aes-256-cbc -pbkdf2 -pass pass:y -a -in e > /dev/null 2>&1; echo $?
openssl rand -hex 8 | wc -c; printf 'GET /hello HTTP/1.0\\r\\n\\r\\n' | openssl s_client -quiet -verify_return_error -CAfile ca.pem -servername files.test -connect files.test:443 2>/dev/null | tail -1
`), 'OpenSSL 3.5.10\nba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad *stdin\nsubject=CN=ure.test\nc.pem: OK\n600\nSignature Verified Successfully\nhidden\n1\n17\nhello\n');
    // It asks for a password without showing it.
    await b.page.keyboard.type('clear; openssl enc -d -aes-256-cbc -pbkdf2 -a -in e\n'); await until(async () => /password:/.test(await screen(b.page)), 'the question');
    await b.page.keyboard.type('x\n'); await until(async () => /password:\s*hidden/.test(await screen(b.page)), () => screen(b.page));
  });
});
