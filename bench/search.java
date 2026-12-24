class search {
  static int find(long[] xs, long key) {
    int lo = 0, hi = xs.length;
    while (lo < hi) { int mid = lo + (hi - lo) / 2; if (xs[mid] < key) lo = mid + 1; else hi = mid; }
    return lo < xs.length && xs[lo] == key ? lo : -1;
  }
  public static void main(String[] a) {
    long[] xs = new long[1000000]; for (int i = 0; i < xs.length; i++) xs[i] = i * 3L;
    long x = 1; int hits = 0;
    for (int i = 0; i < 10000000; i++) { x = (x * 1103515245 + 12345) % 2147483648L; if (find(xs, x % 3000000) >= 0) hits++; }
    System.out.println(hits);
  }
}
