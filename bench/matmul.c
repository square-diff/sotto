#include <stdio.h>
#include <stdlib.h>
static double **make(int n, double s, int zero) {
  double **m = malloc(n * sizeof *m);
  for (int i = 0; i < n; i++) { m[i] = calloc(n, 8); if (!zero) for (int j = 0; j < n; j++) m[i][j] = s * (i - j) * (i + j); }
  return m;
}
int main(void) {
  int n = 600; double **a = make(n, .5, 0), **b = make(n, .25, 0), **c = make(n, 0, 1);
  for (int i = 0; i < n; i++) for (int k = 0; k < n; k++) { double x = a[i][k]; for (int j = 0; j < n; j++) c[i][j] += x * b[k][j]; }
  printf("%.17g\n", c[n / 2][n / 2]);
}
