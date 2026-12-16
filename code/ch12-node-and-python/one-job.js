// One job for libuv's back room, to watch under strace: crypto.pbkdf2 runs
// on a worker thread while the loop waits; the worker wakes the loop when
// the hash is done. Chapter 12.
const crypto = require('node:crypto');
crypto.pbkdf2('gudiya', 'mela', 1000000, 32, 'sha256', (err, key) => {
  console.log(`one job done: ${key.toString('hex').slice(0, 16)}...`);
});
