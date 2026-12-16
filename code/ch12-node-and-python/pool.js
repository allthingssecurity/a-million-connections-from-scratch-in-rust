// Node's back room. Eight slow jobs for libuv's pool (crypto.pbkdf2, about
// 130 ms each on the author's Mac), then a file read and a name lookup,
// which go to the same pool, and pings on a TCP line, which do not. The
// pool has UV_THREADPOOL_SIZE threads (4 when it is not set). Chapter 12.
const crypto = require('node:crypto');
const dns = require('node:dns');
const fs = require('node:fs');
const net = require('node:net');

const ROUNDS = 1000000;
const t0 = performance.now();
const at = () => (performance.now() - t0).toFixed(1).padStart(6) + ' ms';
const say = (what) => console.log(`${at()}  ${what}`);
const size = process.env.UV_THREADPOOL_SIZE || '4 (not set)';

const server = net.createServer((l) => l.on('data', (b) => l.write(b)));
server.listen(0, '127.0.0.1', () => {
  const phone = net.connect(server.address().port, '127.0.0.1', jobs);
  let sent = 0;
  phone.on('data', () => say(`net: the ping came back in ` +
    `${(performance.now() - sent).toFixed(2)} ms (no pool)`));
  for (const ms of [30, 160]) {
    setTimeout(() => { sent = performance.now(); phone.write('ping'); }, ms);
  }
  setTimeout(() => { phone.destroy(); server.close(); }, 1000);
});

function jobs() {
  say(`UV_THREADPOOL_SIZE=${size}: 8 hashes, a file read, a name lookup`);
  for (let i = 1; i <= 8; i++) {
    crypto.pbkdf2('gudiya', 'mela', ROUNDS, 32, 'sha256',
      () => say(`crypto.pbkdf2 ${i} done`));
  }
  fs.readFile(__filename, () => say('fs.readFile done'));
  dns.lookup('localhost', () => say("dns.lookup('localhost') done"));
}
