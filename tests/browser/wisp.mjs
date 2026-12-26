// A small wisp server for the tests (version 1, https://github.com/MercuryWorkshop/wisp-protocol). It reaches nothing but what a test gives it.
import { execFileSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';

/** An authority of its own, and a certificate by it for one name. */
export function certificate(name) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ure-authority-')), at = n => path.join(dir, n), openssl = (...a) => execFileSync('openssl', a, { cwd: dir, stdio: 'pipe' });
  try {
    openssl('req', '-x509', '-addext', 'keyUsage=critical,keyCertSign', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-subj', '/CN=Test authority', '-keyout', 'ca.key', '-out', 'ca.pem');
    openssl('req', '-newkey', 'rsa:2048', '-nodes', '-subj', `/CN=${name}`, '-keyout', 'key.pem', '-out', 'asked.pem');
    fs.writeFileSync(at('for'), `subjectAltName=DNS:${name}\nauthorityKeyIdentifier=keyid\nsubjectKeyIdentifier=hash\n`); openssl('x509', '-req', '-in', 'asked.pem', '-CA', 'ca.pem', '-CAkey', 'ca.key', '-CAcreateserial', '-days', '2', '-extfile', 'for', '-out', 'cert.pem');
    return { ca: fs.readFileSync(at('ca.pem'), 'utf8'), key: fs.readFileSync(at('key.pem')), cert: fs.readFileSync(at('cert.pem')) };
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
}

/** The answer to a DNS question: `names` gives IPv4 addresses. */
function dns(question, names) {
  let i = 12; const parts = [];
  while (question[i]) { parts.push(question.toString('latin1', i + 1, i + 1 + question[i])); i += 1 + question[i]; }
  const end = i + 5, type = question.readUInt16BE(i + 1), address = names[parts.join('.').toLowerCase()], a = address && type === 1;
  const head = Buffer.from(question.subarray(0, end)); head.writeUInt16BE(address ? 0x8180 : 0x8183, 2); head.writeUInt16BE(a ? 1 : 0, 6); head.writeUInt32BE(0, 8);
  return a ? Buffer.concat([head, Buffer.from([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, ...address.split('.').map(Number)])]) : head;
}
/**
 * An answer to a datagram leaves only once the next message has come, which wss://anura.pro does too.
 * `tcp`: where 'address:port' really is on this computer. `names`: what 1.1.1.1 and 8.8.8.8 answer. Offers are refused, as wss://anura.pro does.
 * `secret`: the last part of the path, without which nobody comes in. `refused` is every other path that was tried.
 * `seen` is every address asked for, `server.connections` how many WebSockets were accepted.
 */
export async function wisp({ tcp = {}, names = {}, secret }) {
  const seen = [], open = new Set(), server = http.createServer((q, r) => r.writeHead(426).end()), out = { seen, connections: 0, refused: [] };
  server.on('upgrade', (q, socket) => {
    if (secret && q.url !== `/${secret}/`) { out.refused.push(q.url); return socket.end('HTTP/1.1 404 Not Found\r\n\r\n'); }
    if (q.headers['sec-websocket-protocol']) return socket.end('HTTP/1.1 400 Bad Request\r\n\r\n');
    const accept = crypto.createHash('sha1').update(q.headers['sec-websocket-key'] + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');
    socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`);
    out.connections++; open.add(socket); socket.setNoDelay(true);
    const send = b => { const n = b.length, h = n < 126 ? Buffer.from([0x82, n]) : n < 65536 ? Buffer.from([0x82, 126, n >> 8, n & 255]) : Buffer.concat([Buffer.from([0x82, 127, 0, 0, 0, 0]), Buffer.from([n >>> 24, n >> 16 & 255, n >> 8 & 255, n & 255])]); return !socket.destroyed && socket.write(Buffer.concat([h, b])); };
    const packet = (type, id, body) => { const h = Buffer.alloc(5); h[0] = type; h.writeUInt32LE(id, 1); return send(Buffer.concat([h, body])); }, u32 = n => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };
    const streams = new Map(), held = [], ROOM = 32; packet(3, 0, u32(ROOM));
    const message = m => {
      for (const f of held.splice(0)) f();
      const type = m[0], id = m.readUInt32LE(1), body = m.subarray(5), s = streams.get(id);
      if (type === 1) {
        const udp = body[0] === 2, place = `${body.toString('latin1', 3)}:${body.readUInt16LE(1)}`; seen.push(`${udp ? 'udp' : 'tcp'} ${place}`);
        if (udp) return streams.set(id, { udp: true });
        if (!tcp[place]) return packet(4, id, Buffer.from([0x44]));
        const c = net.connect(tcp[place], '127.0.0.1'); let got = 0; streams.set(id, { c, take: d => { c.write(d); if (++got % (ROOM / 2) === 0) packet(3, id, u32(ROOM)); } });
        c.on('data', d => { if (!packet(2, id, d)) { c.pause(); socket.once('drain', () => c.resume()); } });
        const over = why => { if (streams.delete(id)) packet(4, id, Buffer.from([why])); }; c.on('end', () => over(2)); c.on('error', () => over(3));
      } else if (type === 2 && s) { if (s.udp) { const a = dns(body, names); held.push(() => packet(2, id, a)); } else s.take(Buffer.from(body)); } else if (type === 4 && s) { streams.delete(id); s.c?.end(); }
    };
    let rest = Buffer.alloc(0); socket.on('error', () => {}); socket.on('close', () => { open.delete(socket); for (const s of streams.values()) s.c?.destroy(); });
    socket.on('data', d => {
      rest = Buffer.concat([rest, d]);
      for (;;) {
        if (rest.length < 6) return;
        let n = rest[1] & 127, i = 2; if (n === 126) { n = rest.readUInt16BE(2); i = 4; } else if (n === 127) { if (rest.length < 10) return; n = Number(rest.readBigUInt64BE(2)); i = 10; }
        if (rest.length < i + 4 + n) return;
        const mask = rest.subarray(i, i + 4), data = Buffer.from(rest.subarray(i + 4, i + 4 + n)); for (let k = 0; k < n; k++) data[k] ^= mask[k & 3];
        const op = rest[0] & 15; rest = rest.subarray(i + 4 + n); if (op === 8) socket.end(); else if (op === 2) message(data);
      }
    });
  });
  await new Promise(ok => server.listen(0, '127.0.0.1', ok));
  return Object.assign(out, { url: `ws://127.0.0.1:${server.address().port}/`, close: () => { for (const s of open) s.destroy(); server.close(); } });
}
