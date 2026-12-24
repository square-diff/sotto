class trees {
  static class T { T l, r; }
  static T build(int d) { T t = new T(); if (d > 0) { t.l = build(d - 1); t.r = build(d - 1); } return t; }
  static long count(T t) { return t == null ? 0 : 1 + count(t.l) + count(t.r); }
  public static void main(String[] a) { long s = 0; for (int i = 0; i < 100; i++) s += count(build(16)); System.out.println(s); }
}
