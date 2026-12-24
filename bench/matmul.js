const n = 600, make = s => Array.from({ length: n }, (_, i) => Array.from({ length: n }, (_, j) => s * (i - j) * (i + j)));
const a = make(.5), b = make(.25), c = Array.from({ length: n }, () => new Array(n).fill(0));
for (let i = 0; i < n; i++) for (let k = 0; k < n; k++) { const x = a[i][k]; for (let j = 0; j < n; j++) c[i][j] += x * b[k][j]; }
console.log(c[n / 2][n / 2]);
