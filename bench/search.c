#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
static int64_t find(const int64_t *xs, int64_t n, int64_t key) {
  int64_t lo = 0, hi = n;
  while (lo < hi) { int64_t mid = lo + (hi - lo) / 2; if (xs[mid] < key) lo = mid + 1; else hi = mid; }
  return lo < n && xs[lo] == key ? lo : -1;
}
int main(void) {
  int64_t n = 1000000, *xs = malloc(n * 8), x = 1, hits = 0;
  for (int64_t i = 0; i < n; i++) xs[i] = i * 3;
  for (int i = 0; i < 10000000; i++) { x = (x * 1103515245 + 12345) % 2147483648; if (find(xs, n, x % 3000000) >= 0) hits++; }
  printf("%lld\n", (long long)hits);
}
