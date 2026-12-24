const m = new Map();
let y = 42;
for (let i = 0; i < 5000000; i++) {
  // Same generator; Math.imul keeps the low 31 bits exact.
  y = (Math.imul(y, 1103515245) + 12345) & 0x7fffffff;
  const k = "w" + Math.floor(y / 65536) % 20000; m.set(k, (m.get(k) ?? 0) + 1);
}
console.log(m.size, Math.max(...m.values()));
