// ---- programs that this one starts. Only inside a macOS sandbox, which they inherit.

#include <limits.h>
#include <poll.h>
#include <spawn.h>
#include <sys/wait.h>

#define RUN_MAX_OUTPUT (INT64_C(100) << 20)

// `programs` are the ones it may start, as full paths, or as names in a test; null means any.
// `names` and `values` are all the environment that they get.
typedef struct Run { i64 rc; void (*fin)(void *); struct As *programs, *names, *values; i64 ms; } Run;
static void run_fin(void *p) {
  Run *r = p;
  if (r->programs) rel_As(r->programs);
  rel_As(r->names);
  rel_As(r->values);
}
static inline Run *ret_P(Run *r) { r->rc++; return r; }
static inline void rel_P(Run *r) { if (--r->rc == 0) obj_free(r); }
static Run *run_new(struct As *programs, struct As *names, struct As *values, i64 ms) {
  Run *r = obj_alloc(sizeof *r);
  *r = (Run){ 1, run_fin, programs, names, values, ms };
  return r;
}
static struct As *run_share(struct As *a) { return a ? ret_As(a) : 0; }
static Run *run_timeout(Run *r, i64 ms) {
  return run_new(run_share(r->programs), ret_As(r->names), ret_As(r->values), ms < r->ms ? ms : r->ms);
}

static bool run_is_program(const char *path) {
  struct stat st;
  return !stat(path, &st) && S_ISREG(st.st_mode) && st.st_mode & 0111;
}
/// The folder with Apple's developer tools, or an empty text.
static void run_tools(char dir[PATH_MAX]) {
  if (!realpath("/private/var/db/xcode_select_link", dir) && !realpath("/Library/Developer/CommandLineTools", dir)) *dir = 0;
}
/// Finds a program the way a shell does, and follows links. False when there is none.
static bool run_find(const char *name, char found[PATH_MAX]) {
  char path[PATH_MAX], tools[PATH_MAX];
  const char *dirs = getenv("PATH");
  if (!dirs || !*dirs) dirs = "/usr/bin:/bin:/usr/sbin:/sbin";
  *path = 0;
  if (*name == '/') {
    if (snprintf(path, sizeof path, "%s", name) >= PATH_MAX || !run_is_program(path)) return 0;
  } else {
    for (const char *d = dirs, *end; !*path && d; d = *end ? end + 1 : 0) {
      end = d + strcspn(d, ":");
      // A relative one depends on the directory that the program is started from.
      if (*d == '/' && (snprintf(path, sizeof path, "%.*s/%s", (int)(end - d), d, name) >= PATH_MAX || !run_is_program(path))) *path = 0;
    }
  }
  // Apple's `/usr/bin/git` and its like only look for the real one and start it.
  run_tools(tools);
  if (*tools && !strncmp(path, "/usr/bin/", 9)) {
    char real[PATH_MAX];
    if (snprintf(real, sizeof real, "%s/usr/bin/%s", tools, path + 9) < PATH_MAX && run_is_program(real)) return realpath(real, found);
  }
  return *path && realpath(path, found);
}

/// Whether it is `/bin/sh` or a script for it. That one only starts the shell that the system has chosen.
static bool run_is_sh(const char *path) {
  char top[32] = "";
  FILE *f = fopen(path, "r");
  if (f) { if (!fgets(top, sizeof top, f)) *top = 0; fclose(f); }
  char *at = top + 2 + strspn(top + 2, " ");
  return !strcmp(path, "/bin/sh") || (!strncmp(top, "#!", 2) && !strncmp(at, "/bin/sh", 7) && strchr(" \n", at[7]));
}
static void run_rule(FILE *f, const char *rule, const char *path) {
  fprintf(f, "(allow %s \"", rule);
  for (; *path; path++) {
    if (*path == '"' || *path == '\\') fputc('\\', f);
    fputc(*path, f);
  }
  fputs("\"))", f);
}
/// Adds to the sandbox what starting programs needs. `names` are those that `--allow` gives; none means any.
static const char *run_profile(const char *profile, int count, const char **names) {
  char path[PATH_MAX], *all = 0;
  size_t len;
  FILE *f = open_memstream(&all, &len);
  if (!f) trap("memory", "out of memory");
  fputs(profile, f);
  // No other system service: some of them start programs outside the sandbox.
  fputs("(allow process-fork)(allow signal (target children))(allow file-read-metadata)(allow file-read* file-write* (literal \"/dev/null\"))"
        "(allow file-read* (literal \"/\") (subpath \"/usr\") (subpath \"/bin\") (subpath \"/sbin\") (subpath \"/System\") (subpath \"/opt\")"
        " (subpath \"/Library/Developer\") (subpath \"/Library/Frameworks\") (subpath \"/private/etc\") (subpath \"/private/var/db/dyld\")"
        " (subpath \"/private/var/select\") (literal \"/dev/urandom\") (literal \"/dev/random\"))", f);
  run_tools(path);
  char *app = strstr(path, "/Contents/Developer");
  if (app) *app = 0;
  if (*path) run_rule(f, "file-read* (subpath", path);
  if (!count) fputs("(allow process-exec*)", f);
  else fputs("(allow process-exec-interpreter)", f);
  for (int i = 0; i < count; i++) {
    if (!run_find(names[i], path)) continue;  // `only` says so
    run_rule(f, "process-exec (literal", path);
    run_rule(f, "file-read* (literal", path);
    if (run_is_sh(path) && realpath("/private/var/select/sh", path)) run_rule(f, "process-exec (literal", path);
  }
  if (fclose(f)) trap("memory", "out of memory");
  return all;
}

static const char *run_dir;  // where they start, when not here
/// Says why nothing can be started, or null.
static const char *run_refuses(void) {
#ifdef __APPLE__
  if (testing || confined) return 0;
  return because(K_DENIED, "programs can only be started inside a sandbox of their own, and this one runs in another");
#else
  return testing ? 0 : because(K_DENIED, "programs can only be started on macOS, where the system confines them");
#endif
}
static Str *run_program(Str *name, const char **why) {
  char path[PATH_MAX];
  if ((*why = run_refuses())) return 0;
  if (!name->len || memchr(name->d, 0, name->len) || (strchr(name->d, '/') && *name->d != '/'))
    *why = because(K_INVALID, "name a program, like `git`, or give its full path");
  else if (testing) return ret_s(name);
  else if (run_find(name->d, path)) return str_new(path, strlen(path));
  else *why = because(K_MISSING, "there is no such program");
  return 0;
}
static bool run_allows(Run *r, Str *program) {
  for (i64 i = 0; r->programs && i < r->programs->len; i++) if (str_eq(r->programs->d[i], program)) return 1;
  return !r->programs;
}
static Str *run_only(Run *r, Str *name, Run **out) {
  const char *why;
  Str *program = run_program(name, &why);
  if (program && !run_allows(r, program)) why = because(K_DENIED, "this Run does not allow that program");
  if (why) {
    if (program) rel_s(program);
    return fs_error("only", name, why);
  }
  *out = run_new(As_push(As_new(1), program), ret_As(r->names), ret_As(r->values), r->ms);
  return 0;
}
static Str *run_with_env(Run *r, Str *name, Str *value, Run **out) {
  const char *why = 0;
  if (!name->len || memchr(name->d, 0, name->len) || strchr(name->d, '=')) why = because(K_INVALID, "a variable needs a name, without `=`");
  else if (memchr(value->d, 0, value->len)) why = because(K_INVALID, "the value contains a zero byte");
  else if (!strncmp(name->d, "DYLD_", 5)) why = because(K_DENIED, "it can put other code into the program");
  for (i64 i = 0; !why && i < r->names->len; i++) if (str_eq(r->names->d[i], name)) why = because(K_EXISTS, "this Run already has that variable");
  if (why) return fs_error("with_env", name, why);
  struct As *names = As_slice(r->names, 0, r->names->len), *values = As_slice(r->values, 0, r->values->len);
  *out = run_new(run_share(r->programs), As_push(names, ret_s(name)), As_push(values, ret_s(value)), r->ms);
  return 0;
}
/// The `Run` for `main`. `names` are those that `--allow` gives.
static Run *run_in(int count, const char **names, const char *dir) {
  struct As *programs = count ? As_new(count) : 0;
  for (int i = 0; i < count; i++) {
    char path[PATH_MAX];
    if (run_find(names[i], path)) programs = As_push(programs, str_new(path, strlen(path)));
  }
  run_dir = dir;
  return run_new(programs, As_new(0), As_new(0), INT64_MAX);
}

// What a test gave as replies, each as `run_start` returns them or as an error and its kind, and what took them:
// program, input, count, count, arguments, then name, value, ... of the environment.
static struct As **run_replies, *run_seen;
static i64 run_given, run_taken;
static void run_reply(Run *r, struct As *reply) {
  if (!testing) trap("Run.reply", "this only works in a test");
  run_replies = obj_grow(run_replies, size_of(0, run_given + 1, sizeof *run_replies));
  run_replies[run_given++] = ret_As(reply);
}
/// Before a test tries its next values.
static void run_forget(void) {
  while (run_given) rel_As(run_replies[--run_given]);
  run_taken = 0;
  if (run_seen) rel_As(run_seen);
  run_seen = 0;
}
static struct As *run_started(Run *r) { return run_seen ? ret_As(run_seen) : As_new(0); }
static const char *run_pretend(Run *r, Str *program, struct As *args, Str *input, struct As **out) {
  if (run_taken == run_given) trap_str(here, "Run", fs_error("start", program, "this test has no reply left for this; give one first with `run.reply(...)`"));
  struct As *all = run_seen ? run_seen : As_new(8), *reply = run_replies[run_taken++];
  all = As_push(As_push(all, ret_s(program)), ret_s(input));
  all = As_push(As_push(all, str_int(args->len)), str_int(2 * r->names->len));
  for (i64 i = 0; i < args->len; i++) all = As_push(all, ret_s(args->d[i]));
  for (i64 i = 0; i < r->names->len; i++) all = As_push(As_push(all, ret_s(r->names->d[i])), ret_s(r->values->d[i]));
  run_seen = all;
  if (reply->len == 2) return because(atol(reply->d[1]->d), reply->d[0]->d);
  *out = ret_As(reply);
  return 0;
}

#ifdef __APPLE__
/// Two ends that are not 0, 1 or 2, which may be free and are about to be set in the new program.
static bool run_pipe(int ends[2]) {
  int low[2];
  if (pipe(low)) return 0;
  for (int i = 0; i < 2; i++) { ends[i] = fcntl(low[i], F_DUPFD_CLOEXEC, 3); close(low[i]); }
  return ends[0] >= 0 && ends[1] >= 0;
}
static void run_close(int *fd) { if (*fd >= 0) close(*fd); *fd = -1; }

/// Starts it, feeds it, and collects what it writes. Returns why that failed, or null.
static const char *run_real(Run *r, Str *program, struct As *args, Str *input, struct As **out) {
  const char *why = 0;
  int pipes[3][2] = { { -1, -1 }, { -1, -1 }, { -1, -1 } };
  for (int i = 0; i < 3 && !why; i++) if (!run_pipe(pipes[i])) why = os_error();
  char **argv = obj_alloc(size_of(16, args->len, 8)), **env = obj_alloc(size_of(8, r->names->len, 8));
  argv[0] = program->d;
  for (i64 i = 0; i < args->len; i++) argv[i + 1] = args->d[i]->d;
  argv[args->len + 1] = 0;
  for (i64 i = 0; i < r->names->len; i++) {
    i64 n = r->names->d[i]->len + r->values->d[i]->len + 2;
    env[i] = obj_alloc(n);
    snprintf(env[i], n, "%s=%s", r->names->d[i]->d, r->values->d[i]->d);
  }
  env[r->names->len] = 0;
  pid_t pid = 0;
  if (!why) {
    posix_spawnattr_t attr;
    posix_spawn_file_actions_t acts;
    posix_spawnattr_init(&attr);
    posix_spawnattr_setflags(&attr, POSIX_SPAWN_CLOEXEC_DEFAULT);  // it gets no other open file
    posix_spawn_file_actions_init(&acts);
    for (int i = 0; i < 3; i++) posix_spawn_file_actions_adddup2(&acts, pipes[i][i != 0], i);
    if (run_dir) posix_spawn_file_actions_addchdir_np(&acts, run_dir);
    if ((errno = posix_spawn(&pid, program->d, &acts, &attr, argv, env))) why = os_error();
    posix_spawn_file_actions_destroy(&acts);
    posix_spawnattr_destroy(&attr);
  }
  for (i64 i = 0; i < r->names->len; i++) free(env[i]);
  free(env);
  free(argv);
  for (int i = 0; i < 3; i++) run_close(&pipes[i][i != 0]);
  if (why) {
    for (int i = 0; i < 3; i++) run_close(&pipes[i][i == 0]);
    return why;
  }

  void (*pipe_was)(int) = signal(SIGPIPE, SIG_IGN);
  i64 now = clock_ticks() / 1000000, end = r->ms > INT64_MAX - now ? INT64_MAX : now + r->ms, sent = 0;
  Str *got[3] = { 0, str_alloc(0), str_alloc(0) };
  struct pollfd fds[3];
  for (int i = 0; i < 3; i++) {
    fds[i] = (struct pollfd){ pipes[i][i == 0], i ? POLLIN : POLLOUT };
    fcntl(fds[i].fd, F_SETFL, O_NONBLOCK);
  }
  if (!input->len) run_close(&fds[0].fd);
  while (!why && (fds[1].fd >= 0 || fds[2].fd >= 0)) {
    i64 left = end - clock_ticks() / 1000000;
    if (left <= 0) { why = because(K_TIMEOUT, "it took too long"); break; }
    if (poll(fds, 3, end == INT64_MAX ? -1 : left > 60000 ? 60000 : (int)left) < 0) continue;
    if (fds[0].fd >= 0 && fds[0].revents) {
      ssize_t n = write(fds[0].fd, input->d + sent, input->len - sent);
      if (n > 0) sent += n;
      // One that does not read all its input is not a mistake.
      if (sent == input->len || (n < 0 && errno != EAGAIN && errno != EINTR)) run_close(&fds[0].fd);
    }
    for (int i = 1; i < 3; i++) {
      if (fds[i].fd < 0 || !fds[i].revents) continue;
      got[i] = str_reserve(got[i], got[i]->len + 65536);
      ssize_t n = read(fds[i].fd, got[i]->d + got[i]->len, 65536);
      if (n > 0) got[i]->len += n;
      else if (n == 0 || (errno != EAGAIN && errno != EINTR)) run_close(&fds[i].fd);
      if (got[1]->len + got[2]->len > RUN_MAX_OUTPUT) why = because(K_OTHER, "it wrote over 100 MB");
    }
  }
  for (int i = 0; i < 3; i++) run_close(&fds[i].fd);
  signal(SIGPIPE, pipe_was);
  // shortcut: programs that it started itself go on; to end them too it needs a process group, which Ctrl-C would then miss.
  if (why) kill(pid, SIGKILL);
  int status = 0;
  for (pid_t p; (p = waitpid(pid, &status, why || end == INT64_MAX ? 0 : WNOHANG)) != pid;) {
    if (p < 0 && errno != EINTR) break;
    if (why || end == INT64_MAX) continue;
    if (clock_ticks() / 1000000 >= end) { why = because(K_TIMEOUT, "it took too long"); kill(pid, SIGKILL); }
    else usleep(500);
  }
  if (!why) {
    for (int i = 1; i < 3; i++) got[i]->d[got[i]->len] = 0;
    i64 code = WIFSIGNALED(status) ? 128 + WTERMSIG(status) : WEXITSTATUS(status);
    *out = As_push(As_push(As_push(As_new(3), str_int(code)), ret_s(got[1])), ret_s(got[2]));
  }
  rel_s(got[1]);
  rel_s(got[2]);
  return why;
}
#endif

/// The result is the status, what it wrote, and what it wrote as errors.
static Str *run_start(Run *r, struct As *args, Str *input, struct As **out) {
  const char *why = run_refuses();
  if (!why && (!r->programs || r->programs->len != 1)) why = because(K_INVALID, "first limit the Run to one program with `only`");
  for (i64 i = 0; !why && i < args->len; i++) if (memchr(args->d[i]->d, 0, args->d[i]->len)) why = because(K_INVALID, "an argument contains a zero byte");
  Str *program = r->programs && r->programs->len == 1 ? ret_s(r->programs->d[0]) : str_alloc(0);
  if (!why && testing) why = run_pretend(r, program, args, input, out);
#ifdef __APPLE__
  else if (!why) why = run_real(r, program, args, input, out);
#endif
  Str *err = why ? fs_error("start", program, why) : 0;
  rel_s(program);
  return err;
}
