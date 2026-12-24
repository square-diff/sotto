#[derive(Clone, Copy)]
struct B { x: f64, y: f64, z: f64, vx: f64, vy: f64, vz: f64, m: f64 }
fn advance(b: &mut [B], dt: f64) {
    let n = b.len();
    for i in 0..n {
        let mut p = b[i];
        for j in i + 1..n {
            let q = &mut b[j];
            let (dx, dy, dz) = (p.x - q.x, p.y - q.y, p.z - q.z);
            let d2 = dx * dx + dy * dy + dz * dz;
            let mag = dt / (d2 * d2.sqrt());
            p.vx -= dx * q.m * mag; p.vy -= dy * q.m * mag; p.vz -= dz * q.m * mag;
            q.vx += dx * p.m * mag; q.vy += dy * p.m * mag; q.vz += dz * p.m * mag;
        }
        p.x += dt * p.vx; p.y += dt * p.vy; p.z += dt * p.vz;
        b[i] = p;
    }
}
fn energy(b: &[B]) -> f64 {
    let mut e = 0.0;
    for i in 0..b.len() {
        let p = b[i];
        e += 0.5 * p.m * (p.vx * p.vx + p.vy * p.vy + p.vz * p.vz);
        for q in &b[i + 1..] { let (dx, dy, dz) = (p.x - q.x, p.y - q.y, p.z - q.z); e -= p.m * q.m / (dx * dx + dy * dy + dz * dz).sqrt(); }
    }
    e
}
fn main() {
    let raw = [[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0], [4.841431442464721, -1.1603200440274284, -0.10362204447112311, 0.001660076642744037, 0.007699011184197404, -6.90460016972063e-05, 0.0009547919384243266], [8.34336671824458, 4.124798564124305, -0.4035234171143214, -0.002767425107262411, 0.004998528012349172, 2.3041729757376393e-05, 0.0002858859806661308], [12.894369562139131, -15.111151401698631, -0.22330757889265573, 0.002964601375647616, 0.0023784717395948095, -2.9658956854023756e-05, 4.366244043351563e-05], [15.379697114850917, -25.919314609987964, 0.17925877295037118, 0.0026806777249038932, 0.001628241700382423, -9.515922545197159e-05, 5.1513890204661145e-05]];
    let s = 4.0 * 3.141592653589793 * 3.141592653589793;
    let mut b: Vec<B> = raw.iter().map(|r: &[f64; 7]| B { x: r[0], y: r[1], z: r[2], vx: r[3] * 365.24, vy: r[4] * 365.24, vz: r[5] * 365.24, m: r[6] * s }).collect();
    let (mut px, mut py, mut pz) = (0.0, 0.0, 0.0);
    for p in &b { px += p.vx * p.m; py += p.vy * p.m; pz += p.vz * p.m; }
    b[0].vx = -px / s; b[0].vy = -py / s; b[0].vz = -pz / s;
    for _ in 0..5_000_000 { advance(&mut b, 0.01); }
    println!("{:.9}", energy(&b));
}
