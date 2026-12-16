// Node's echo server: every byte a phone sends goes back on its line.
// One process, Node's one loop; no cluster. On 127.0.0.1 and the port
// given (2300 if none). Chapter 12.
const net = require('node:net');

const port = Number(process.argv[2] || 2300);
net.createServer((line) => {
  line.on('data', (bytes) => line.write(bytes));
  line.on('error', () => {});
}).listen(port, '127.0.0.1');
