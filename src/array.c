struct $N { i64 rc; void (*fin)(void *); i64 len, cap; $T d[]; };
static void $N_fin(void *p) {
  struct $N *a = p;
  for (i64 i = 0; i < a->len; i++) { $RELEASE }
  if ($WIPE) wipe(a->d, a->cap * sizeof a->d[0]);
}
static struct $N *$N_new(i64 cap) {
  struct $N *a = obj_alloc(size_of(sizeof *a, cap, sizeof a->d[0]));
  a->rc = 1; a->fin = $FIN; a->len = 0; a->cap = cap;
  return a;
}
static NOINLINE struct $N *$N_slice(struct $N *a, i64 from, i64 to) {
  struct $N *b = $N_new(to - from);
  for (i64 i = from; i < to; i++) b->d[i - from] = $RETAIN;
  b->len = to - from;
  return b;
}
static inline struct $N *$N_unique(struct $N *a) {
  if (LIKELY(a->rc == 1)) return a;
  struct $N *b = $N_slice(a, 0, a->len);
  a->rc--;
  return b;
}
static NOINLINE struct $N *$N_grow(struct $N *a) {
  i64 cap = a->cap < 4 ? 4 : size_of(0, a->cap, 2);
  if (!$WIPE) {
    a = obj_grow(a, size_of(sizeof *a, cap, sizeof a->d[0]));
    a->cap = cap;
    return a;
  }
  struct $N *b = $N_new(cap);
  memcpy(b->d, a->d, a->len * sizeof a->d[0]);
  b->len = a->len;
  wipe(a->d, a->cap * sizeof a->d[0]);
  free(a);
  return b;
}
static inline struct $N *$N_push(struct $N *a, $T v) {
  a = $N_unique(a);
  if (UNLIKELY(a->len == a->cap)) a = $N_grow(a);
  a->d[a->len++] = v;
  return a;
}
static struct $N *$N_insert(struct $N *a, i64 at, $T v) {
  a = $N_push(a, v);
  memmove(a->d + at + 1, a->d + at, (a->len - 1 - at) * sizeof a->d[0]);
  a->d[at] = v;
  return a;
}
static void $N_reverse(struct $N *a) {
  for (i64 i = 0, j = a->len - 1; i < j; i++, j--) { $T v = a->d[i]; a->d[i] = a->d[j]; a->d[j] = v; }
}
/// A stable merge sort. The bounds never depend on what `before` says, so it cannot lead outside the array.
static void $N_sort_by(struct $N *a, const Frame *up, bool (*before)(const Frame *, $T, $T)) {
  i64 n = a->len;
  if (n < 2) return;
  $T *from = a->d;
  $T *to = obj_alloc(size_of(0, n, sizeof *to));
  $T *spare = to;
  for (i64 w = 1; w < n; w *= 2) {
    for (i64 lo = 0; lo < n; lo += 2 * w) {
      i64 mid = lo + w < n ? lo + w : n, hi = mid + w < n ? mid + w : n, i = lo, j = mid;
      for (i64 k = lo; k < hi; k++) to[k] = j < hi && (i == mid || before(up, from[j], from[i])) ? from[j++] : from[i++];
    }
    $T *t = from; from = to; to = t;
  }
  if (from != a->d) memcpy(a->d, from, n * sizeof *from);
  if ($WIPE) wipe(spare, n * sizeof *spare);
  free(spare);
}
static struct $N *$N_repeat($T v, i64 n) {
  struct $N *a = $N_new(n);
  for (i64 i = 0; i < n; i++) a->d[i] = $RETAIN_V;
  a->len = n;
  return a;
}
