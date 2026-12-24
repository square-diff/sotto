const n = 1000000, xs = new Float64Array(n); for (let i = 0; i < n; i++) xs[i] = i * 3;
function find(key) {
  let lo = 0, hi = n;
  while (lo < hi) { const mid = lo + ((hi - lo) >> 1); if (xs[mid] < key) lo = mid + 1; else hi = mid; }
  return lo < n && xs[lo] === key ? lo : -1;
}
let x = 1, hits = 0;
for (let i = 0; i < 10000000; i++) { x = (Math.imul(x, 1103515245) + 12345) & 0x7fffffff; if (find(x % 3000000) >= 0) hits++; }
console.log(hits);
