import Foundation
struct B { var x, y, z, vx, vy, vz, m: Double }
func advance(_ b: inout [B], _ dt: Double) {
  let n = b.count
  for i in 0..<n {
    var p = b[i]
    for j in stride(from: i + 1, to: n, by: 1) {
      var q = b[j]
      let dx = p.x - q.x, dy = p.y - q.y, dz = p.z - q.z
      let d2 = dx * dx + dy * dy + dz * dz, mag = dt / (d2 * d2.squareRoot())
      p.vx -= dx * q.m * mag; p.vy -= dy * q.m * mag; p.vz -= dz * q.m * mag
      q.vx += dx * p.m * mag; q.vy += dy * p.m * mag; q.vz += dz * p.m * mag
      b[j] = q
    }
    p.x += dt * p.vx; p.y += dt * p.vy; p.z += dt * p.vz
    b[i] = p
  }
}
func energy(_ b: [B]) -> Double {
  var e = 0.0
  for i in 0..<b.count {
    let p = b[i]
    e += 0.5 * p.m * (p.vx * p.vx + p.vy * p.vy + p.vz * p.vz)
    for q in b[(i + 1)...] { let dx = p.x - q.x, dy = p.y - q.y, dz = p.z - q.z; e -= p.m * q.m / (dx * dx + dy * dy + dz * dz).squareRoot() }
  }
  return e
}
let S = 4 * 3.141592653589793 * 3.141592653589793
let raw: [[Double]] = [[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0], [4.841431442464721, -1.1603200440274284, -0.10362204447112311, 0.001660076642744037, 0.007699011184197404, -6.90460016972063e-05, 0.0009547919384243266], [8.34336671824458, 4.124798564124305, -0.4035234171143214, -0.002767425107262411, 0.004998528012349172, 2.3041729757376393e-05, 0.0002858859806661308], [12.894369562139131, -15.111151401698631, -0.22330757889265573, 0.002964601375647616, 0.0023784717395948095, -2.9658956854023756e-05, 4.366244043351563e-05], [15.379697114850917, -25.919314609987964, 0.17925877295037118, 0.0026806777249038932, 0.001628241700382423, -9.515922545197159e-05, 5.1513890204661145e-05]]
func run() {
  var b = raw.map { r in B(x: r[0], y: r[1], z: r[2], vx: r[3] * 365.24, vy: r[4] * 365.24, vz: r[5] * 365.24, m: r[6] * S) }
  var px = 0.0, py = 0.0, pz = 0.0
  for p in b { px += p.vx * p.m; py += p.vy * p.m; pz += p.vz * p.m }
  b[0].vx = -px / S; b[0].vy = -py / S; b[0].vz = -pz / S
  for _ in 0..<5_000_000 { advance(&b, 0.01) }
  print(String(format: "%.9f", energy(b)))
}
run()
