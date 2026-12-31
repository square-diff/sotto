// Sotto runtime. The compiler puts this at the top of every program.
#define _DARWIN_C_SOURCE
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <math.h>
#include <signal.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/random.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>

typedef int64_t i64;
typedef uint64_t u64;
#define LIKELY(x) __builtin_expect(!!(x), 1)
#define UNLIKELY(x) __builtin_expect(!!(x), 0)
#define NOINLINE __attribute__((noinline))
#define COLD __attribute__((noinline, cold, noreturn))
// Reference count of static data: far from zero, and never 1, so it is always copied before a change.
#define IMMORTAL (INT64_C(1) << 62)
// Set in programs made by `sotto test`: nothing prints, waits or connects for real.
static bool testing;
static bool confined;  // whether the sandbox closed

// ---- stopping

static struct termios saved_tty;
static volatile sig_atomic_t tty_hidden;

static void show_tty(void) {
  if (tty_hidden) tcsetattr(0, TCSANOW, &saved_tty);
  tty_hidden = 0;
}
// The calls that led here, innermost first. Each caller passes one on its own stack to each function of the program.
typedef struct Frame { const struct Frame *up; const char *call; } Frame;
static const Frame *here;  // the same during calls of the runtime that can stop the program because of their arguments
static void show_path(const Frame *up) {
  i64 n = 0, i = 0;
  for (const Frame *f = up; f; f = f->up) n++;
  for (const Frame *f = up; f; f = f->up, i++) {
    if (n <= 20 || i < 10 || i >= n - 5) fprintf(stderr, "  in %s\n", f->call);
    else if (i == 10) fprintf(stderr, "  ... %lld more calls\n", (long long)n - 15);
  }
}
// The line on the values that a test is trying, if it takes any. Signal handlers print it too.
static const char *volatile case_line;
static void show_case(void) {
  if (case_line && write(2, case_line, strlen(case_line))) {}
}
static COLD void trap_at(const Frame *up, const char *at, const char *why) {
  fflush(stdout);
  show_tty();
  fprintf(stderr, "trap: %s: %s\n", at, why);
  show_path(up);
  show_case();
  _exit(101);
}
static COLD void trap(const char *at, const char *why) { trap_at(here, at, why); }
static void on_overflow(int sig) {
  // Sotto code cannot reach a bad address any other way than by running off the stack.
  static const char msg[] = "trap: stack overflow\n";
  show_tty();
  if (write(2, msg, sizeof msg - 1)) {}
  show_case();
  _exit(101);
}
static void on_interrupt(int sig) {
  show_tty();
  signal(sig, SIG_DFL);
  raise(sig);
}

// ---- memory

static i64 size_of(i64 base, i64 n, i64 each) {
  i64 r;
  if (UNLIKELY(__builtin_mul_overflow(n, each, &r) || __builtin_add_overflow(r, base, &r))) trap("memory", "out of memory");
  return r;
}
static inline void *obj_alloc(i64 n) {
  void *p = malloc(n);
  if (UNLIKELY(!p)) trap("memory", "out of memory");
  return p;
}
static inline void *obj_grow(void *p, i64 n) {
  p = realloc(p, n);
  if (UNLIKELY(!p)) trap("memory", "out of memory");
  return p;
}
static void wipe(void *p, size_t n) {
  memset(p, 0, n);
  __asm__ volatile("" : : "r"(p) : "memory");
}

typedef struct Obj { i64 rc; void (*fin)(void *); } Obj;
// Dead objects wait in a list instead of recursing, so freeing a long chain cannot overflow the stack.
static Obj *dead;
static bool freeing;
static NOINLINE void obj_free(void *p) {
  Obj *o = p;
  if (!o->fin) { free(o); return; }
  o->rc = (i64)(intptr_t)dead;
  dead = o;
  if (freeing) return;
  freeing = 1;
  while (dead) {
    o = dead;
    dead = (Obj *)(intptr_t)o->rc;
    o->fin(o);
    free(o);
  }
  freeing = 0;
}

// ---- strings

typedef struct Str { i64 rc, len, cap, secret; char d[]; } Str;  // d[len] is always 0

static Str *str_alloc(i64 cap) {
  Str *s = obj_alloc(size_of(sizeof *s + 1, cap, 1));
  s->rc = 1; s->len = 0; s->cap = cap; s->secret = 0; s->d[0] = 0;
  return s;
}
static NOINLINE void str_free(Str *s) {
  if (s->secret) wipe(s->d, s->cap);
  free(s);
}
static inline Str *ret_s(Str *s) { s->rc++; return s; }
static inline void rel_s(Str *s) { if (--s->rc == 0) str_free(s); }
static inline void str_mark(Str *s) { s->secret = 1; }

static Str *str_new(const char *d, i64 n) {
  Str *s = str_alloc(n);
  memcpy(s->d, d, n);
  s->d[n] = 0;
  s->len = n;
  return s;
}
/// Makes room for `cap` bytes in a string nobody else holds.
static Str *str_reserve(Str *s, i64 cap) {
  if (cap <= s->cap) return s;
  if (cap < s->cap * 2) cap = s->cap * 2;
  if (!s->secret) {
    s = obj_grow(s, size_of(sizeof *s + 1, cap, 1));
    s->cap = cap;
    return s;
  }
  Str *t = str_alloc(cap);
  memcpy(t->d, s->d, s->len + 1);
  t->len = s->len;
  t->secret = 1;
  str_free(s);
  return t;
}
static Str *str_append(Str *a, Str *b) {
  i64 n = b->len, total = size_of(a->len, n, 1);
  bool same = a == b;
  if (a->rc != 1) {
    Str *t = str_alloc(total);
    memcpy(t->d, a->d, a->len);
    t->len = a->len;
    t->secret = a->secret;
    a->rc--;
    a = t;
    same = 0;
  } else {
    a = str_reserve(a, total);
  }
  memcpy(a->d + a->len, same ? a->d : b->d, n);
  a->len = total;
  a->d[total] = 0;
  return a;
}
static Str *str_join(i64 n, Str **parts) {
  i64 total = 0;
  for (i64 i = 0; i < n; i++) total = size_of(total, parts[i]->len, 1);
  Str *s = str_alloc(total);
  for (i64 i = 0; i < n; i++) {
    memcpy(s->d + s->len, parts[i]->d, parts[i]->len);
    s->len += parts[i]->len;
  }
  s->d[total] = 0;
  return s;
}
static inline bool str_eq(Str *a, Str *b) {
  return a == b || (a->len == b->len && !memcmp(a->d, b->d, a->len));
}
static int str_cmp(Str *a, Str *b) {
  int c = memcmp(a->d, b->d, a->len < b->len ? a->len : b->len);
  return c ? c : (a->len > b->len) - (a->len < b->len);
}

// Constant-time helpers. The empty asm hides values from the optimizer, which could otherwise add a branch.
static inline u64 hide(u64 x) {
  __asm__ volatile("" : "+r"(x));
  return x;
}
static inline bool ct_bool(bool x) { return (bool)hide(x); }
static inline i64 ct_select(bool c, i64 a, i64 b) {
  u64 m = 0 - hide(c);
  return (i64)(((u64)a & m) | ((u64)b & ~m));
}
static NOINLINE bool str_ct_eq(Str *a, Str *b) {
  if (a->len != b->len) return 0;  // length is public
  u64 diff = 0;
  for (i64 i = 0; i < a->len; i++) diff = hide(diff | (unsigned char)(a->d[i] ^ b->d[i]));
  return (bool)hide(((diff - 1) >> 63) & 1);
}

static i64 str_at(Str *s, Str *sub, i64 from) {
  if (sub->len > s->len - from) return -1;
  if (!sub->len) return from;
  char *p = memmem(s->d + from, s->len - from, sub->d, sub->len);
  return p ? p - s->d : -1;
}
static bool str_find(Str *s, Str *sub, i64 *out) {
  i64 i = str_at(s, sub, 0);
  if (out && i >= 0) *out = i;
  return i >= 0;
}
static bool str_starts_with(Str *s, Str *p) { return s->len >= p->len && !memcmp(s->d, p->d, p->len); }
static bool str_ends_with(Str *s, Str *p) { return s->len >= p->len && !memcmp(s->d + s->len - p->len, p->d, p->len); }
static bool is_space(char c) { return c == ' ' || (c >= '\t' && c <= '\r'); }
static Str *str_trim(Str *s) {
  i64 a = 0, b = s->len;
  while (a < b && is_space(s->d[a])) a++;
  while (b > a && is_space(s->d[b - 1])) b--;
  return str_new(s->d + a, b - a);
}
static Str *str_lower(Str *s) {
  Str *t = str_new(s->d, s->len);
  for (i64 i = 0; i < t->len; i++) if (t->d[i] >= 'A' && t->d[i] <= 'Z') t->d[i] += 32;
  return t;
}
static Str *str_upper(Str *s) {
  Str *t = str_new(s->d, s->len);
  for (i64 i = 0; i < t->len; i++) if (t->d[i] >= 'a' && t->d[i] <= 'z') t->d[i] -= 32;
  return t;
}
static Str *str_replace(Str *s, Str *from, Str *to) {
  Str *out = str_alloc(s->len);
  i64 i = 0;
  for (;;) {
    i64 j = str_at(s, from, i), n = (j < 0 ? s->len : j) - i;
    out = str_reserve(out, size_of(out->len + n, to->len, 1));
    memcpy(out->d + out->len, s->d + i, n);
    out->len += n;
    if (j < 0) break;
    memcpy(out->d + out->len, to->d, to->len);
    out->len += to->len;
    i = j + from->len;
  }
  out->d[out->len] = 0;
  return out;
}
static Str *str_int(i64 n) {
  char b[24], *p = b + sizeof b;
  u64 u = n < 0 ? 0 - (u64)n : (u64)n;
  do *--p = '0' + u % 10; while (u /= 10);
  if (n < 0) *--p = '-';
  return str_new(p, b + sizeof b - p);
}
static Str *str_float(double x) {
  char b[40];
  if (isnan(x)) return str_new("nan", 3);
  if (isinf(x)) return x < 0 ? str_new("-inf", 4) : str_new("inf", 3);
  // 15 digits always survive the trip for normal numbers, and %g drops trailing zeros.
  for (int p = fabs(x) < 2.3e-308 ? 1 : 15; p <= 17; p++) {
    snprintf(b, sizeof b, "%.*g", p, x);
    if (strtod(b, 0) == x) break;
  }
  if (!strpbrk(b, ".e")) strcat(b, ".0");
  return str_new(b, strlen(b));
}
static Str *str_fixed(double x, i64 digits) {
  char b[512];
  return str_new(b, snprintf(b, sizeof b, "%.*f", (int)digits, x));
}
/// Fills with spaces up to `n` bytes.
static Str *str_pad(Str *s, i64 n, bool left) {
  if (n <= s->len) return ret_s(s);
  Str *t = str_alloc(n);
  memset(t->d, ' ', n);
  memcpy(t->d + (left ? n - s->len : 0), s->d, s->len);
  t->d[n] = 0;
  t->len = n;
  return t;
}
static Str *str_bool(bool b) { return b ? str_new("true", 4) : str_new("false", 5); }
static Str *str_byte(i64 n) {
  char c = (char)n;
  return str_new(&c, 1);
}
static bool parse_int(Str *s, i64 *out) {
  i64 i = s->len && s->d[0] == '-', r = 0;
  bool neg = i;
  if (i == s->len) return 0;
  for (; i < s->len; i++) {
    if (s->d[i] < '0' || s->d[i] > '9') return 0;
    int d = s->d[i] - '0';
    if (__builtin_mul_overflow(r, 10, &r) || __builtin_add_overflow(r, neg ? -d : d, &r)) return 0;
  }
  *out = r;
  return 1;
}
static bool parse_float(Str *s, double *out) {
  // strtod also takes spaces, hex, inf and nan, so check the shape first.
  char *p = s->d;
  #define DIGITS if (*p < '0' || *p > '9') return 0; while (*p >= '0' && *p <= '9') p++;
  if (*p == '-') p++;
  DIGITS
  if (*p == '.') { p++; DIGITS }
  if (*p == 'e' || *p == 'E') { p++; if (*p == '+' || *p == '-') p++; DIGITS }
  if (p != s->d + s->len) return 0;
  *out = strtod(s->d, 0);
  return isfinite(*out);
}

//ARRAY_OF_STR
static inline struct As *ret_As(struct As *a) { a->rc++; return a; }
static inline void rel_As(struct As *a) { if (--a->rc == 0) obj_free(a); }

static struct As *str_split(Str *s, Str *sep) {
  struct As *a = As_new(4);
  i64 i = 0, j;
  while ((j = str_at(s, sep, i)) >= 0) {
    a = As_push(a, str_new(s->d + i, j - i));
    i = j + sep->len;
  }
  return As_push(a, str_new(s->d + i, s->len - i));
}
static Str *str_concat(struct As *a, Str *sep) {
  i64 total = 0;
  for (i64 i = 0; i < a->len; i++) total = size_of(size_of(total, a->d[i]->len, 1), i > 0, sep->len);
  Str *s = str_alloc(total);
  char *p = s->d;
  for (i64 i = 0; i < a->len; i++) {
    if (i) { memcpy(p, sep->d, sep->len); p += sep->len; }
    memcpy(p, a->d[i]->d, a->d[i]->len);
    p += a->d[i]->len;
  }
  *p = 0;
  s->len = total;
  return s;
}
static int cmp_int(const void *a, const void *b) { i64 x = *(i64 *)a, y = *(i64 *)b; return (x > y) - (x < y); }
static int cmp_float(const void *a, const void *b) {
  double x = *(double *)a, y = *(double *)b;
  if (isnan(x) || isnan(y)) return isnan(x) - isnan(y);  // NaN goes last
  return (x > y) - (x < y);
}
static int cmp_str(const void *a, const void *b) { return str_cmp(*(Str **)a, *(Str **)b); }

// ---- the text of values, for a failed `assert`

static bool said_enough(Str *out) { return out->len > 1000; }
static Str *say(Str *out, Str *more) {
  if (!said_enough(out)) out = str_append(out, more);
  rel_s(more);
  return out;
}
static Str *say_quoted(Str *out, Str *s) {
  char b[8];
  out = say(out, str_new("\"", 1));
  for (i64 i = 0; i < s->len && !said_enough(out); i++) {
    unsigned char c = s->d[i];
    int n = c == '\n' ? snprintf(b, sizeof b, "\\n") : c == '"' || c == '\\' ? snprintf(b, sizeof b, "\\%c", c)
          : c < 32 || c == 127 ? snprintf(b, sizeof b, "\\x%02x", c) : snprintf(b, sizeof b, "%c", c);
    out = say(out, str_new(b, n));
  }
  return say(out, str_new("\"", 1));
}
static Str *say_end(Str *out) {
  Str *more = str_new(" ...", 4);
  if (said_enough(out)) out = str_append(out, more);
  rel_s(more);
  return out;
}

// ---- hashing: SipHash-1-3 with a random key, so crafted keys cannot force collisions

static u64 hash_key[2];
#define ROT(x, n) ((x) << (n) | (x) >> (64 - (n)))
#define SIP a += b; b = ROT(b, 13) ^ a; a = ROT(a, 32); c += d; d = ROT(d, 16) ^ c; \
            a += d; d = ROT(d, 21) ^ a; c += b; b = ROT(b, 17) ^ c; c = ROT(c, 32);
static inline uint32_t sip(const char *p, i64 n) {
  u64 a = hash_key[0] ^ 0x736f6d6570736575, b = hash_key[1] ^ 0x646f72616e646f6d;
  u64 c = hash_key[0] ^ 0x6c7967656e657261, d = hash_key[1] ^ 0x7465646279746573;
  u64 m, last = (u64)n << 56;
  for (; n >= 8; n -= 8, p += 8) { memcpy(&m, p, 8); d ^= m; SIP a ^= m; }
  for (i64 i = 0; i < n; i++) last |= (u64)(unsigned char)p[i] << (8 * i);
  d ^= last; SIP a ^= last;
  c ^= 0xff; SIP SIP SIP
  a ^= b ^ c ^ d;
  return (uint32_t)(a ^ a >> 32);
}
static inline uint32_t hash_str(Str *s) { return sip(s->d, s->len); }
static inline uint32_t hash_int(i64 n) { return sip((char *)&n, 8); }
static inline bool same_int(i64 a, i64 b) { return a == b; }

// ---- console, environment, clock, random

static Str *io_seen;  // what a test printed
static void io_out(Str *s, bool newline) {
  if (testing) {
    Str *line = newline ? str_new("\n", 1) : str_alloc(0);
    if (!io_seen) io_seen = str_alloc(0);
    io_seen = str_append(str_append(io_seen, s), line);
    rel_s(line);
  }
  fwrite(s->d, 1, s->len, stdout);
  if (newline) putchar('\n');
}
static void io_err(Str *s) {
  fflush(stdout);
  fwrite(s->d, 1, s->len, stderr);
  fputc('\n', stderr);
}
static COLD void trap_str(const Frame *up, const char *at, Str *why) {
  fflush(stdout);
  show_tty();
  fprintf(stderr, "trap: %s: ", at);
  io_err(why);
  show_path(up);
  show_case();
  _exit(101);
}
static bool io_line(bool secret, Str **out) {
  static char buf[65536];
  static ssize_t at, end;
  bool any = 0, hidden = 0;
  Str *s = str_alloc(80);
  s->secret = secret;
  if (secret && isatty(0) && !tcgetattr(0, &saved_tty)) {
    struct termios t = saved_tty;
    t.c_lflag &= ~(tcflag_t)ECHO;
    tty_hidden = hidden = 1;
    signal(SIGINT, on_interrupt);
    signal(SIGTERM, on_interrupt);
    if (tcsetattr(0, TCSAFLUSH, &t)) trap("Console.read_secret", "cannot turn off terminal echo");
  }
  fflush(stdout);  // the prompt; only now, so that nothing typed after it is echoed or dropped
  for (bool done = 0; !done;) {
    if (at == end) {
      do end = read(0, buf, sizeof buf); while (end < 0 && errno == EINTR);
      at = 0;
      if (end <= 0) { end = 0; break; }
    }
    any = 1;
    char *nl = memchr(buf + at, '\n', end - at);
    i64 n = (nl ? nl : buf + end) - (buf + at);
    s = str_reserve(s, size_of(s->len, n, 1));
    memcpy(s->d + s->len, buf + at, n);
    s->len += n;
    s->d[s->len] = 0;
    if (secret) wipe(buf + at, n);
    at += n + (nl != 0);
    done = nl != 0;
  }
  if (hidden) { show_tty(); fputc('\n', stderr); }
  if (any) *out = s; else rel_s(s);
  return any;
}

static int main_argc;
static char **main_argv;
// `names` are the variables that it can read; null means any, and the arguments too.
typedef struct Env { i64 rc; void (*fin)(void *); struct As *names; } Env;
static void env_fin(void *p) { if (((Env *)p)->names) rel_As(((Env *)p)->names); }
static inline Env *ret_V(Env *e) { e->rc++; return e; }
static inline void rel_V(Env *e) { if (--e->rc == 0) obj_free(e); }
static Env *env_new(struct As *names) {
  Env *e = obj_alloc(sizeof *e);
  *e = (Env){ 1, env_fin, names };
  return e;
}
static bool env_allows(Env *e, Str *name) {
  for (i64 i = 0; e->names && i < e->names->len; i++) if (str_eq(e->names->d[i], name)) return 1;
  return !e->names;
}
static Env *env_only(Env *e, struct As *names) {
  struct As *both = As_new(names->len);
  for (i64 i = 0; i < names->len; i++) if (env_allows(e, names->d[i])) both = As_push(both, ret_s(names->d[i]));
  return env_new(both);
}
// What a test set: name, value, name, value.
static struct As *env_vars, *env_words;
static void env_set(Str *name, Str *value) {
  if (!env_vars) env_vars = As_new(8);
  env_vars = As_push(As_push(env_vars, ret_s(name)), ret_s(value));
}
static void env_set_args(struct As *a) {
  if (env_words) rel_As(env_words);
  env_words = ret_As(a);
}
static struct As *env_args(Env *e) {
  if (testing && env_words && !e->names) return ret_As(env_words);
  struct As *a = As_new(4);
  if (testing || e->names) return a;
  for (int i = 1; i < main_argc; i++) a = As_push(a, str_new(main_argv[i], strlen(main_argv[i])));
  return a;
}
static const char *const env_endings[] = { $ENDINGS 0 };  // of words in names that hold a secret
static const char *const env_about[] = { $ABOUT 0 };  // of names that hold none, whatever else is in them
static const char *const env_secrets[] = { $SECRETS 0 };  // names that the program reads with `secret`
static bool ends_in(const char *s, i64 len, const char *const *all) {
  for (; *all; all++) {
    i64 n = strlen(*all);
    if (len >= n && !strncasecmp(s + len - n, *all, n)) return 1;
  }
  return 0;
}
static bool is_letter(char c) { return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z'); }
/// Whether a name says that it holds a secret.
static bool env_hides(Str *name) {
  for (int i = 0; env_secrets[i]; i++) if (!strcmp(name->d, env_secrets[i])) return 1;
  if (ends_in(name->d, name->len, env_about)) return 0;
  for (i64 i = 1; i <= name->len; i++) if (!is_letter(name->d[i]) && ends_in(name->d, i, env_endings)) return 1;
  return 0;
}
/// Whether a value is a URL with a password in it, like `postgres://user:password@host/db`.
static bool has_password(const char *v) {
  while ((v = strstr(v, "://"))) {
    v += 3;
    size_t n = strcspn(v, "/?# \n");
    const char *colon = memchr(v, ':', n);
    if (colon && memchr(colon, '@', n - (colon - v))) return 1;
  }
  return 0;
}
static COLD void env_refuse(Str *name, const char *does) {
  char why[200];
  snprintf(why, sizeof why, "`%.100s` %s; read it with `env.secret`", name->d, does);
  trap("Env.get", why);
}
static bool env_get(Env *e, Str *name, bool secret, Str **out) {
  if (memchr(name->d, 0, name->len) || !env_allows(e, name)) return 0;
  if (!secret && env_hides(name)) env_refuse(name, "may hold a secret");
  const char *v = testing ? 0 : getenv(name->d);
  i64 n = v ? strlen(v) : 0;
  for (i64 i = testing && env_vars ? env_vars->len - 2 : -1; i >= 0 && !v; i -= 2) {
    if (str_eq(env_vars->d[i], name)) { v = env_vars->d[i + 1]->d; n = env_vars->d[i + 1]->len; }
  }
  if (!v) return 0;
  if (!secret && has_password(v)) env_refuse(name, "holds a URL with a password");
  *out = str_new(v, n);  // a copy, because a secret one is marked, and a test may hold this
  return 1;
}
// The clock of a test moves only by sleeping. It starts at 2026-01-01, and stops before `ticks` could overflow.
static i64 slept;
#define MAX_SLEPT (INT64_MAX / 1000000)
static i64 clock_now(void) {
  if (testing) return INT64_C(1767225600000) + slept;
  struct timespec t;
  clock_gettime(CLOCK_REALTIME, &t);
  return (i64)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}
static i64 clock_ticks(void) {
  if (testing) return slept * 1000000;
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return (i64)t.tv_sec * 1000000000 + t.tv_nsec;
}
/// Waits `ms` milliseconds; not at all when that is negative.
static void clock_sleep(i64 ms) {
  fflush(stdout);
  if (ms <= 0) return;
  if (testing) { slept = ms > MAX_SLEPT - slept ? MAX_SLEPT : slept + ms; return; }
  struct timespec t = { ms / 1000, ms % 1000 * 1000000 };
  while (nanosleep(&t, &t) && errno == EINTR) {}
}
static void random_fill(void *p, i64 n) {
  for (char *c = p; n > 0; c += 256, n -= 256)
    if (getentropy(c, n < 256 ? n : 256)) trap("Random", "no randomness available");
}
static i64 random_int(i64 lo, i64 hi) {
  u64 span = (u64)hi - (u64)lo + 1, r;  // 0 means the full 64-bit range
  u64 limit = span ? UINT64_MAX - (UINT64_MAX % span + 1) % span : UINT64_MAX;
  do random_fill(&r, 8); while (r > limit);
  return (i64)((u64)lo + (span ? r % span : r));
}
static Str *random_bytes(i64 n) {
  Str *s = str_alloc(n);
  random_fill(s->d, n);
  s->d[n] = 0;
  s->len = n;
  return s;
}

// ---- files

typedef struct Files { i64 rc; void (*fin)(void *); int dir; bool readonly; } Files;  // dir < 0: not confined
static void files_fin(void *p) {
  Files *f = p;
  if (f->dir >= 0) close(f->dir);
}
static inline Files *ret_F(Files *f) { f->rc++; return f; }
static inline void rel_F(Files *f) { if (--f->rc == 0) obj_free(f); }
static Files *files_new(int dir, bool readonly) {
  Files *f = obj_alloc(sizeof *f);
  *f = (Files){ 1, files_fin, dir, readonly };
  return f;
}
static Files *files_root(void) { return files_new(-1, 0); }

// `ErrorKind` in Sotto, in the order of ERROR_KINDS in gen.rs.
enum { K_MISSING, K_DENIED, K_EXISTS, K_INVALID, K_TIMEOUT, K_UNREACHABLE, K_OTHER };
// The kind of the error that a call is about to return. The compiler sets it to K_OTHER before each.
static i64 err_kind;
static const char *because(i64 kind, const char *why) { err_kind = kind; return why; }
static const char *os_error(void) {
  switch (errno) {
    case ENOENT: case ENOTDIR: err_kind = K_MISSING; break;
    case EACCES: case EPERM: case EROFS: err_kind = K_DENIED; break;
    case EEXIST: case ENOTEMPTY: err_kind = K_EXISTS; break;
    case EINVAL: case EISDIR: case ENAMETOOLONG: case ELOOP: err_kind = K_INVALID; break;
    case ETIMEDOUT: err_kind = K_TIMEOUT; break;
    default: err_kind = K_OTHER;
  }
  return strerror(errno);
}
static Str *fs_error(const char *what, Str *path, const char *why) {
  Str *s = str_alloc(0), *parts[] = { str_new(what, strlen(what)), str_new(" \"", 2), path, str_new("\": ", 3), str_new(why, strlen(why)) };
  rel_s(s);
  s = str_join(5, parts);
  rel_s(parts[0]); rel_s(parts[1]); rel_s(parts[3]); rel_s(parts[4]);
  return s;
}
#define NO_LINKS because(K_DENIED, "symbolic links are refused here")
typedef struct Spot { int dir; char *name; char *copy; const char *why; } Spot;

/// Finds the directory and the last name of a path. A confined `Files` walks one component at a
/// time from its open directory, refusing links, so nothing outside can be reached or raced.
static Spot fs_spot(Files *f, Str *p, bool writes) {
  Spot s = { AT_FDCWD, p->d, 0, 0 };
  if (writes && f->readonly) { s.why = because(K_DENIED, "this Files is read-only"); return s; }
  if (memchr(p->d, 0, p->len)) { s.why = because(K_INVALID, "path contains a zero byte"); return s; }
  if (f->dir < 0) return s;
  if (p->d[0] == '/') { s.why = because(K_DENIED, "absolute paths are refused here"); return s; }
  s.copy = obj_alloc(p->len + 1);
  memcpy(s.copy, p->d, p->len + 1);
  s.dir = fcntl(f->dir, F_DUPFD_CLOEXEC, 0);
  s.name = 0;
  if (s.dir < 0) s.why = os_error();
  for (char *save, *c = strtok_r(s.copy, "/", &save); c && !s.why; c = strtok_r(0, "/", &save)) {
    if (!strcmp(c, ".")) continue;
    if (!strcmp(c, "..")) { s.why = because(K_DENIED, "`..` is refused here"); break; }
    if (s.name) {
      int next = openat(s.dir, s.name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
      if (next < 0) { s.why = os_error(); break; }
      close(s.dir);
      s.dir = next;
    }
    s.name = c;
  }
  if (!s.name) s.name = p->len ? "." : "";
  return s;
}
static void fs_done(Spot *s) {
  int e = errno;
  if (s->copy && s->dir >= 0) close(s->dir);
  free(s->copy);
  errno = e;
}
/// Opens a path. Returns an error, or null with `*fd` set.
static Str *fs_open(Files *f, Str *p, int flags, const char *what, int *fd) {
  Spot s = fs_spot(f, p, (flags & O_ACCMODE) != O_RDONLY);
  if (!s.why) {
    *fd = openat(s.dir, s.name, flags | O_CLOEXEC | (f->dir >= 0 ? O_NOFOLLOW : 0), 0666);
    if (*fd < 0) s.why = errno == ELOOP && f->dir >= 0 ? NO_LINKS : os_error();
  }
  fs_done(&s);
  return s.why ? fs_error(what, p, s.why) : 0;
}
/// Up to `count` bytes, beginning at byte `from`.
static Str *fs_read(Files *f, Str *p, i64 from, i64 count, Str **out) {
  if (from < 0 || count < 0) return fs_error("read", p, because(K_INVALID, "a position or a count cannot be below 0"));
  int fd;
  Str *err = fs_open(f, p, O_RDONLY, "read", &fd);
  if (err) return err;
  struct stat st;
  bool known = !fstat(fd, &st);
  // A pipe is gone after one piece, and opening it again would wait forever.
  if (count < INT64_MAX && known && !S_ISREG(st.st_mode) && !S_ISDIR(st.st_mode)) {
    close(fd);
    return fs_error("read", p, because(K_INVALID, "only an ordinary file can be read in pieces"));
  }
  i64 room = known && st.st_size > from ? st.st_size - from + 1 : 4096;
  Str *s = str_alloc(room < count ? room : count);
  s->secret = 1;  // so that growing wipes the old copy, in case this is a secret
  // Linux refuses a position that no file can have. That is past the end, like any other.
  bool past = from && lseek(fd, from, SEEK_SET) < 0;
  ssize_t n = past && errno != EINVAL ? -1 : 0;
  while (!past && s->len < count) {
    if (s->len == s->cap) s = str_reserve(s, s->cap + 1);
    i64 left = count - s->len;
    n = read(fd, s->d + s->len, s->cap - s->len < left ? s->cap - s->len : left);
    if (n < 0 && errno == EINTR) n = 0;
    else if (n <= 0) break;
    s->len += n;
  }
  if (n < 0) { err = fs_error("read", p, os_error()); rel_s(s); close(fd); return err; }
  close(fd);
  s->d[s->len] = 0;
  s->secret = 0;
  *out = s;
  return 0;
}
static Str *fs_write(Files *f, Str *p, Str *data, bool append) {
  int fd;
  Str *err = fs_open(f, p, O_WRONLY | O_CREAT | (append ? O_APPEND : O_TRUNC), "write", &fd);
  if (err) return err;
  for (i64 i = 0; i < data->len && !err;) {
    ssize_t n = write(fd, data->d + i, data->len - i);
    if (n >= 0) i += n;
    else if (errno != EINTR) err = fs_error("write", p, os_error());
  }
  if (close(fd) && !err) err = fs_error("write", p, os_error());
  return err;
}
static Str *fs_remove(Files *f, Str *p) {
  Spot s = fs_spot(f, p, 1);
  if (!s.why && unlinkat(s.dir, s.name, 0)) s.why = os_error();
  fs_done(&s);
  return s.why ? fs_error("remove", p, s.why) : 0;
}
static Str *fs_make_dir(Files *f, Str *p) {
  Spot s = fs_spot(f, p, 1);
  if (!s.why && mkdirat(s.dir, s.name, 0777)) s.why = os_error();
  fs_done(&s);
  return s.why ? fs_error("make_dir", p, s.why) : 0;
}
static Str *fs_remove_dir(Files *f, Str *p) {
  Spot s = fs_spot(f, p, 1);
  if (!s.why && unlinkat(s.dir, s.name, AT_REMOVEDIR)) s.why = os_error();
  fs_done(&s);
  return s.why ? fs_error("remove_dir", p, s.why) : 0;
}
static const char *fs_stat(Files *f, Str *p, bool follow, struct stat *st) {
  Spot s = fs_spot(f, p, 0);
  if (!s.why && fstatat(s.dir, s.name, st, follow && f->dir < 0 ? 0 : AT_SYMLINK_NOFOLLOW)) s.why = os_error();
  if (!s.why && follow && S_ISLNK(st->st_mode)) s.why = NO_LINKS;
  fs_done(&s);
  return s.why;
}
static bool fs_exists(Files *f, Str *p) {
  struct stat st;
  return !fs_stat(f, p, 1, &st);
}
static bool fs_is(Files *f, Str *p, mode_t kind) {
  struct stat st;
  return !fs_stat(f, p, kind != S_IFLNK, &st) && (st.st_mode & S_IFMT) == kind;
}
static Str *fs_size(Files *f, Str *p, i64 *out) {
  struct stat st;
  const char *why = fs_stat(f, p, 1, &st);
  if (!why && !S_ISREG(st.st_mode)) why = because(K_INVALID, "this is not a file");
  if (!why) *out = st.st_size;
  return why ? fs_error("size", p, why) : 0;
}
static Str *fs_modified(Files *f, Str *p, i64 *out) {
  struct stat st;
  const char *why = fs_stat(f, p, 1, &st);
  if (why) return fs_error("modified", p, why);
#ifdef __APPLE__
  struct timespec t = st.st_mtimespec;
#else
  struct timespec t = st.st_mtim;
#endif
  *out = (i64)t.tv_sec * 1000 + t.tv_nsec / 1000000;
  return 0;
}
/// With a `/` after it, the system would follow a link.
static void fs_no_slash(Spot *s, Str *p) {
  i64 n = p->len;
  while (n > 1 && p->d[n - 1] == '/') n--;
  if (s->why || n == p->len) return;
  s->name = s->copy = obj_alloc(n + 1);
  memcpy(s->copy, p->d, n);
  s->copy[n] = 0;
}
/// Moves the last name of each path and follows neither, so a link at the target is replaced, not written through.
static Str *fs_rename(Files *f, Str *from, Str *to) {
  Spot a = fs_spot(f, from, 1);
  i64 kind = err_kind;
  Spot b = fs_spot(f, to, 1);
  if (a.why) err_kind = kind;
  if (f->dir < 0) { fs_no_slash(&a, from); fs_no_slash(&b, to); }
  struct stat st;
  const char *why = a.why ? a.why : b.why;
  if (!why && f->dir >= 0 && !fstatat(a.dir, a.name, &st, AT_SYMLINK_NOFOLLOW) && S_ISLNK(st.st_mode)) why = NO_LINKS;
  if (!why && renameat(a.dir, a.name, b.dir, b.name)) why = os_error();
  fs_done(&a);
  fs_done(&b);
  if (!why) return 0;
  Str *mid = str_new("\" to \"", 6), *both = str_join(3, (Str *[]){ from, mid, to }), *err = fs_error("rename", both, why);
  rel_s(mid);
  rel_s(both);
  return err;
}
static Str *fs_list(Files *f, Str *p, struct As **out) {
  int fd;
  Str *err = fs_open(f, p, O_RDONLY | O_DIRECTORY, "list", &fd);
  if (err) return err;
  DIR *d = fdopendir(fd);
  if (!d) { err = fs_error("list", p, os_error()); close(fd); return err; }
  struct As *a = As_new(8);
  for (struct dirent *e; (errno = 0, e = readdir(d));)
    if (strcmp(e->d_name, ".") && strcmp(e->d_name, "..")) a = As_push(a, str_new(e->d_name, strlen(e->d_name)));
  if (errno) { err = fs_error("list", p, os_error()); rel_As(a); closedir(d); return err; }
  closedir(d);
  qsort(a->d, a->len, sizeof a->d[0], cmp_str);
  *out = a;
  return 0;
}
static Str *fs_only(Files *f, Str *p, Files **out) {
  int fd;
  Str *err = fs_open(f, p, O_RDONLY | O_DIRECTORY, "only", &fd);
  if (!err) *out = files_new(fd, f->readonly);
  return err;
}
static Files *fs_readonly(Files *f) {
  int fd = f->dir < 0 ? -1 : fcntl(f->dir, F_DUPFD_CLOEXEC, 0);
  if (f->dir >= 0 && fd < 0) trap("Files.readonly", strerror(errno));
  return files_new(fd, 1);
}
/// The `Files` for `main` when `--allow Files=dir` limits it.
static Files *files_in(const char *dir) {
  int fd = open(dir, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
  if (fd < 0) trap(dir, strerror(errno));
  return files_new(fd, 0);
}

// ---- start and end

#ifdef __APPLE__
int sandbox_init(const char *profile, uint64_t flags, char **error);
#endif

static void rt_start(int argc, char **argv, const char *profile, bool secrets) {
  main_argc = argc;
  main_argv = argv;
  struct rlimit none = { 0, 0 };
  setrlimit(RLIMIT_CORE, &none);
  random_fill(hash_key, sizeof hash_key);
  static char alt[65536];
  stack_t ss = { .ss_sp = alt, .ss_size = sizeof alt };
  sigaltstack(&ss, 0);
  struct sigaction sa = { .sa_handler = on_overflow, .sa_flags = SA_ONSTACK };
  sigaction(SIGSEGV, &sa, 0);
  sigaction(SIGBUS, &sa, 0);
#ifdef __APPLE__
#ifdef __arm64__
  // Ask the CPU to run instructions in time that does not depend on their data (PSTATE.DIT).
  if (secrets) __asm__ volatile("msr s3_3_c4_c2_5, %0" : : "r"((u64)1 << 24));
#endif
  // A second wall behind the type checker. It fails when the program is already sandboxed, which is fine.
  char *err;
  confined = !sandbox_init(profile, 0, &err);
#endif
}
static void rt_flush(void) {
  if (fflush(stdout) || ferror(stdout)) {
    fputs("error: cannot write output\n", stderr);
    _exit(1);
  }
}
