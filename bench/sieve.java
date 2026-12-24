class sieve { public static void main(String[] a) {
  int n = 50000000, count = 0; boolean[] c = new boolean[n + 1];
  for (int i = 2; i <= n; i++) if (!c[i]) { count++; for (long j = (long) i * i; j <= n; j += i) c[(int) j] = true; }
  System.out.println(count); } }
