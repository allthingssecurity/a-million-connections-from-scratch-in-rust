// Node's echo server, with three kinds of work a phone can ask for. A
// message with "hash" in it is answered after crypto.pbkdf2Sync (on the
// loop's own thread); "json" after JSON.parse of the desk's register, a
// list of 400,000 notices (on the loop's thread too); "pool" after
// crypto.pbkdf2, the same hash, in libuv's back room. Anything else is
// sent straight back. On 127.0.0.1 and the port given. Chapter 12.
const net = require('node:net');
const crypto = require('node:crypto');

const port = Number(process.argv[2] || 2300);
const ROUNDS = 300000; // pbkdf2 rounds: about 40 ms on the author's Mac
const notice = 'Gudiya, 5 years, red frock, lost near ghat 3.';
const register = JSON.stringify(
  Array.from({ length: 400000 }, (_, id) => ({ id, notice, ghat: id % 9 })));

net.createServer((line) => {
  line.on('data', (bytes) => {
    const asks = bytes.toString('latin1');
    if (asks.includes('hash')) {
      crypto.pbkdf2Sync('gudiya', 'mela', ROUNDS, 32, 'sha256');
      line.write(bytes);
    } else if (asks.includes('json')) {
      JSON.parse(register);
      line.write(bytes);
    } else if (asks.includes('pool')) {
      crypto.pbkdf2('gudiya', 'mela', ROUNDS, 32, 'sha256',
        () => line.write(bytes));
    } else {
      line.write(bytes);
    }
  });
  line.on('error', () => {});
}).listen(port, '127.0.0.1');
console.log(`block.js: register ${register.length} bytes of JSON`);
