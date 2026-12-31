
// ---- values for tests that take them: the same in every run, small ones first

#define CASES 1000
static u64 make_state;
static i64 case_no, make_size, make_left;  // `make_left` bounds the parts of all values of one case together
static bool make_wild;  // in the second half, whether extreme values join in

static u64 make_next(void) {  // SplitMix64
  u64 x = make_state += 0x9e3779b97f4a7c15;
  x = (x ^ x >> 30) * 0xbf58476d1ce4e5b9;
  x = (x ^ x >> 27) * 0x94d049bb133111eb;
  return x ^ x >> 31;
}
static i64 make_below(i64 n) { return (i64)(make_next() % (u64)n); }
/// Whether to stop going deeper.
static bool make_ends(i64 depth) { return depth > 5 || make_left <= 0; }
static i64 make_len(i64 depth) {
  i64 n = make_ends(depth) ? 0 : make_below((make_size >> (depth + 1)) + 1);
  if (n > make_left) n = make_left;
  make_left -= n + 1;
  return n;
}
static i64 make_int(void) {
  static const i64 ends[] = { INT64_MIN, INT64_MIN + 1, INT64_MAX - 1, INT64_MAX };
  if (make_wild && !make_below(4)) {
    if (make_below(2)) return ends[make_below(4)];
    u64 n = make_next() >> make_below(64);  // of any length
    return (i64)(make_below(2) ? n : 0 - n);
  }
  return make_below(2 * make_size + 1) - make_size;
}
static double make_float(void) {
  static const double ends[] = { -0.0, 0.1, 5e-324, 1e-300, 9007199254740993.0, 1.7976931348623157e308, -1.7976931348623157e308 };
  if (make_wild && !make_below(4)) return make_below(2) ? ends[make_below(7)] : (double)make_int() / 1000;
  return (double)(make_below(8 * make_size + 1) - 4 * make_size) / 4;
}
static Str *make_str(void) {
  static const char plain[] = "aabbcAZ019 ,.-_/", odd[] = "\n\r\t\"'\\{}<&%=:;\0\x7f";
  static const char *const wide[] = { "\xc3\xa9", "\xe2\x82\xac", "\xf0\x9f\x98\x80" };
  Str *s = str_alloc(0);
  for (i64 n = make_below(make_size + 1); n > 0; n--) {
    i64 k = make_below(make_wild ? 8 : 16), i = k ? make_below(sizeof plain - 1) : make_below(sizeof odd - 1);
    const char *w = make_wild && k == 1 ? wide[make_below(3)] : 0;
    Str *more = w ? str_new(w, strlen(w)) : str_new((k ? plain : odd) + i, 1);
    s = str_append(s, more);
    rel_s(more);
  }
  return s;
}

static void on_alarm(int sig) {
  show_case();
  signal(sig, SIG_DFL);
  raise(sig);
}
/// Starts from nothing: other values, and a world in which nothing happened yet.
static void case_start(i64 n) {
  if (!n) sigaction(SIGALRM, &(struct sigaction){ .sa_handler = on_alarm, .sa_flags = SA_ONSTACK }, 0);
  case_no = make_state = n;
  make_wild = n >= CASES / 2;
  make_size = make_wild ? 20 : n * 21 / (CASES / 2);
  make_left = 200;
  if (io_seen) rel_s(io_seen);
  if (env_vars) rel_As(env_vars);
  if (env_words) rel_As(env_words);
  io_seen = 0;
  env_vars = env_words = 0;
  slept = 0;
}
/// Keeps the text of the values, which it takes over.
static void case_ready(Str *values) {
  static Str *line;
  char end[60];
  values = say_end(values);
  snprintf(end, sizeof end, " (case %lld of %d)\n", (long long)case_no + 1, CASES);
  Str *parts[] = { str_new("  with ", 7), values, str_new(end, strlen(end)) }, *old = line;
  line = str_join(3, parts);
  case_line = line->d;
  for (int i = 0; i < 3; i++) rel_s(parts[i]);
  if (old) rel_s(old);
}
/// An empty directory for this case.
static const char *case_dir(const char *dir) {
  static char path[4096];
  snprintf(path, sizeof path, "%s/%lld", dir, (long long)case_no);
  if (mkdir(path, 0777)) trap(path, strerror(errno));
  return path;
}
