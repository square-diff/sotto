class nbody {
 static class B { double x, y, z, vx, vy, vz, m; }
 static final int n = 5;
 static void advance(B[] b, double dt) {
  for (int i = 0; i < n; i++) {
    B p = b[i];
    for (int j = i + 1; j < n; j++) {
      B q = b[j];
      double dx = p.x - q.x, dy = p.y - q.y, dz = p.z - q.z, d2 = dx * dx + dy * dy + dz * dz, mag = dt / (d2 * Math.sqrt(d2));
      p.vx -= dx * q.m * mag; p.vy -= dy * q.m * mag; p.vz -= dz * q.m * mag;
      q.vx += dx * p.m * mag; q.vy += dy * p.m * mag; q.vz += dz * p.m * mag;
    }
    p.x += dt * p.vx; p.y += dt * p.vy; p.z += dt * p.vz;
  }
}
 static double energy(B[] b) {
  double e = 0;
  for (int i = 0; i < n; i++) {
    B p = b[i];
    e += .5 * p.m * (p.vx * p.vx + p.vy * p.vy + p.vz * p.vz);
    for (int j = i + 1; j < n; j++) { B q = b[j]; double dx = p.x - q.x, dy = p.y - q.y, dz = p.z - q.z; e -= p.m * q.m / Math.sqrt(dx * dx + dy * dy + dz * dz); }
  }
  return e;
}
 public static void main(String[] a) {
  double[][] raw = {{0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0}, {4.841431442464721, -1.1603200440274284, -0.10362204447112311, 0.001660076642744037, 0.007699011184197404, -6.90460016972063e-05, 0.0009547919384243266}, {8.34336671824458, 4.124798564124305, -0.4035234171143214, -0.002767425107262411, 0.004998528012349172, 2.3041729757376393e-05, 0.0002858859806661308}, {12.894369562139131, -15.111151401698631, -0.22330757889265573, 0.002964601375647616, 0.0023784717395948095, -2.9658956854023756e-05, 4.366244043351563e-05}, {15.379697114850917, -25.919314609987964, 0.17925877295037118, 0.0026806777249038932, 0.001628241700382423, -9.515922545197159e-05, 5.1513890204661145e-05}};
  double S = 4 * 3.141592653589793 * 3.141592653589793, px = 0, py = 0, pz = 0;
  B[] b = new B[n];
  for (int i = 0; i < n; i++) { double[] r = raw[i]; B p = b[i] = new B(); p.x = r[0]; p.y = r[1]; p.z = r[2]; p.vx = r[3] * 365.24; p.vy = r[4] * 365.24; p.vz = r[5] * 365.24; p.m = r[6] * S; px += p.vx * p.m; py += p.vy * p.m; pz += p.vz * p.m; }
  b[0].vx = -px / S; b[0].vy = -py / S; b[0].vz = -pz / S;
  for (int i = 0; i < 5000000; i++) advance(b, .01);
  System.out.printf("%.9f%n", energy(b));
 }
}
