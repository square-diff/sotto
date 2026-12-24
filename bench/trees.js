const build = d => d === 0 ? { l: null, r: null } : { l: build(d - 1), r: build(d - 1) };
const count = t => t === null ? 0 : 1 + count(t.l) + count(t.r);
let s = 0; for (let i = 0; i < 100; i++) s += count(build(16)); console.log(s);
