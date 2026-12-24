class matmul {
  static double[][] make(int n, double s) { double[][] m = new double[n][n]; for (int i = 0; i < n; i++) for (int j = 0; j < n; j++) m[i][j] = s * (i - j) * (i + j); return m; }
  public static void main(String[] x) {
    int n = 600; double[][] a = make(n, .5), b = make(n, .25), c = new double[n][n];
    for (int i = 0; i < n; i++) for (int k = 0; k < n; k++) { double v = a[i][k]; for (int j = 0; j < n; j++) c[i][j] += v * b[k][j]; }
    System.out.println(c[n / 2][n / 2]);
  }
}
