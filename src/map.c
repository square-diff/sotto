// Entries sit in insertion order; `idx` is an open-addressing table of entry numbers
// (-1 empty, -2 removed) with at least twice as many slots as `cap`.
struct $N_entry { $K k; $V v; uint32_t hash; bool live; };
struct $N { i64 rc; void (*fin)(void *); i64 len, used, cap, mask; int32_t *idx; struct $N_entry *e; };
static void $N_fin(void *p) {
  struct $N *m = p;
  for (i64 i = 0; i < m->used; i++) if (m->e[i].live) { $RELEASE_K $RELEASE_V }
  if ($WIPE && m->e) wipe(m->e, m->cap * sizeof *m->e);
  free(m->e);
  free(m->idx);
}
static struct $N *$N_new(void) {
  struct $N *m = obj_alloc(sizeof *m);
  memset(m, 0, sizeof *m);
  m->rc = 1; m->fin = $N_fin;
  return m;
}
static void $N_link(struct $N *m, i64 n) {
  u64 i = m->e[n].hash & m->mask;
  while (m->idx[i] != -1) i = (i + 1) & m->mask;
  m->idx[i] = (int32_t)n;
}
/// Moves live entries into fresh storage with room for `cap`.
static NOINLINE void $N_resize(struct $N *m, i64 cap) {
  if (cap > 1 << 29) trap("map", "map is too large");
  struct $N_entry *old = m->e;
  i64 slots = cap * 2, used = 0;
  m->e = obj_alloc(size_of(0, cap, sizeof *m->e));
  for (i64 i = 0; i < m->used; i++) if (old[i].live) m->e[used++] = old[i];
  if ($WIPE && old) wipe(old, m->cap * sizeof *old);
  free(old);
  free(m->idx);
  m->idx = obj_alloc(size_of(0, slots, sizeof *m->idx));
  memset(m->idx, 0xff, slots * sizeof *m->idx);
  m->cap = cap; m->used = used; m->mask = slots - 1;
  for (i64 i = 0; i < used; i++) $N_link(m, i);
}
static NOINLINE struct $N *$N_copy(struct $N *m) {
  struct $N *b = $N_new();
  i64 cap = 4;
  while (cap < m->len) cap *= 2;
  $N_resize(b, cap);
  for (i64 i = 0; i < m->used; i++) if (m->e[i].live) {
    b->e[b->used] = (struct $N_entry){ $RETAIN_K, $RETAIN_V, m->e[i].hash, 1 };
    $N_link(b, b->used++);
  }
  b->len = b->used;
  return b;
}
static inline struct $N *$N_unique(struct $N *m) {
  if (LIKELY(m->rc == 1)) return m;
  m->rc--;
  return $N_copy(m);
}
/// Slot in `idx` that holds the key, or -1.
static inline i64 $N_slot(struct $N *m, $K k, uint32_t hash) {
  if (!m->len) return -1;
  for (u64 i = hash & m->mask;; i = (i + 1) & m->mask) {
    int32_t n = m->idx[i];
    if (n == -1) return -1;
    if (n >= 0 && m->e[n].hash == hash && $SAME(m->e[n].k, k)) return i;
  }
}
static $V *$N_get(struct $N *m, $K k) {
  i64 s = $N_slot(m, k, $HASH(k));
  return s < 0 ? 0 : &m->e[m->idx[s]].v;
}
static struct $N *$N_set(struct $N *m, $K k, $V v) {
  m = $N_unique(m);
  uint32_t hash = $HASH(k);
  i64 s = $N_slot(m, k, hash);
  if (s >= 0) {
    i64 i = m->idx[s];
    $DROP_K
    $RELEASE_V
    m->e[i].v = v;
    return m;
  }
  if (m->used == m->cap) $N_resize(m, m->cap < 4 ? 4 : m->len > m->cap / 2 ? m->cap * 2 : m->cap);
  m->e[m->used] = (struct $N_entry){ k, v, hash, 1 };
  $N_link(m, m->used++);
  m->len++;
  return m;
}
static bool $N_remove(struct $N *m, $K k, $V *out) {
  i64 s = $N_slot(m, k, $HASH(k));
  if (s < 0) return 0;
  i64 i = m->idx[s];
  *out = m->e[i].v;
  $RELEASE_K
  if ($WIPE) wipe(&m->e[i].v, sizeof m->e[i].v);
  m->e[i].live = 0;
  m->idx[s] = -2;
  m->len--;
  return 1;
}
