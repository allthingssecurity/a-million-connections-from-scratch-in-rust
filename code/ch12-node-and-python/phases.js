// Node's loop in phases: one file read, and from its callback a timer of
// 0 ms and an "immediate". Which runs first says which phase comes next.
const fs = require('node:fs');
const t0 = performance.now();
const at = () => (performance.now() - t0).toFixed(3) + ' ms';

fs.readFile(__filename, () => {
  console.log(`poll:   the file read's callback, at ${at()}`);
  setTimeout(() => console.log(`timers: setTimeout(0), at ${at()}`), 0);
  setImmediate(() => console.log(`check:  setImmediate, at ${at()}`));
  process.nextTick(() => console.log(`(next tick, before any phase), at ${at()}`));
});
console.log(`the script's own code, at ${at()}`);
