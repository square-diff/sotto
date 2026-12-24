// ---- network: HTTP through the system's libcurl, which is loaded when the program starts

#include <dlfcn.h>

// From curl.h. These numbers are part of its stable interface; loading it by hand means that nobody
// needs its headers to compile Sotto.
enum {
  C_WRITEDATA = 10001, C_ERRORBUFFER = 10010, C_POSTFIELDS = 10015, C_USERAGENT = 10018, C_HTTPHEADER = 10023,
  C_HEADERDATA = 10029, C_SSLVERSION = 32, C_CUSTOMREQUEST = 10036, C_NOBODY = 44, C_NOSIGNAL = 99,
  C_ACCEPT_ENCODING = 10102, C_TIMEOUT_MS = 155, C_CONNECTTIMEOUT_MS = 156, C_NOPROXY = 10177, C_PROTOCOLS = 181,
  C_SUPPRESS_CONNECT_HEADERS = 265, C_CURLU = 10282, C_WRITEFUNCTION = 20011, C_HEADERFUNCTION = 20079,
  C_POSTFIELDSIZE_LARGE = 30120, I_REDIRECT_URL = 0x100000 + 31, I_RESPONSE_CODE = 0x200000 + 2,
  U_URL = 0, U_SCHEME, U_USER, U_PASSWORD, U_HOST = 5, U_PORT, U_PATH, U_QUERY, U_FRAGMENT, U_ZONEID, U_DEFAULT_PORT = 1, U_PATH_AS_IS = 1 << 4
};
#define NET_MAX_BODY (INT64_C(100) << 20)
#define NET_MAX_REDIRECTS 10
#define NET_MAX_MS 300000

typedef struct Lines { char *data; struct Lines *next; } Lines;  // struct curl_slist
static struct {
  int (*global_init)(long);
  void *(*easy_init)(void);
  void (*easy_reset)(void *);
  int (*easy_setopt)(void *, int, ...);
  int (*easy_getinfo)(void *, int, ...);
  int (*easy_perform)(void *);
  const char *(*easy_strerror)(int);
  Lines *(*slist_append)(Lines *, const char *);
  void (*slist_free_all)(Lines *);
  void *(*url)(void);
  void (*url_cleanup)(void *);
  int (*url_set)(void *, int, const char *, unsigned);
  int (*url_get)(void *, int, char **, unsigned);
  void (*free)(void *);
} curl;
static void *curl_handle;  // one for the whole program, so that connections are used again

/// Runs before the sandbox closes. When it fails, every request says so.
static void net_start(void) {
  static const char *files[] = { "/usr/lib/libcurl.4.dylib", "libcurl.so.4", "libcurl-gnutls.so.4" };
  static const char *names[] = {
    "curl_global_init", "curl_easy_init", "curl_easy_reset", "curl_easy_setopt", "curl_easy_getinfo",
    "curl_easy_perform", "curl_easy_strerror", "curl_slist_append", "curl_slist_free_all", "curl_url",
    "curl_url_cleanup", "curl_url_set", "curl_url_get", "curl_free"
  };
  void *lib = 0;
  for (int i = 0; i < 3 && !lib; i++) lib = dlopen(files[i], RTLD_NOW);
  if (!lib) return;
  for (size_t i = 0; i < sizeof names / sizeof *names; i++)
    if (!(((void **)&curl)[i] = dlsym(lib, names[i]))) return;
  if (!curl.global_init(3)) curl_handle = curl.easy_init();
}

// `hosts` are the origins it may talk to, like "https://api.example.com:443"; null means any.
// `names` and `values` are headers that every request carries. Only a Net with one origin has them.
// A request may take `ms`, with all its redirects.
typedef struct Net { i64 rc; void (*fin)(void *); struct As *hosts, *names, *values; i64 ms; } Net;
static void net_fin(void *p) {
  Net *n = p;
  if (n->hosts) rel_As(n->hosts);
  rel_As(n->names);
  rel_As(n->values);
}
static inline Net *ret_N(Net *n) { n->rc++; return n; }
static inline void rel_N(Net *n) { if (--n->rc == 0) obj_free(n); }
static Net *net_new(struct As *hosts, struct As *names, struct As *values, i64 ms) {
  Net *n = obj_alloc(sizeof *n);
  *n = (Net){ 1, net_fin, hosts, names, values, ms };
  return n;
}
static Net *net_any(void) { return net_new(0, As_new(0), As_new(0), NET_MAX_MS); }
static Net *net_none(Net *n) { return net_new(As_new(0), As_new(0), As_new(0), n->ms); }
static Net *net_timeout(Net *n, i64 ms) {
  return net_new(n->hosts ? ret_As(n->hosts) : 0, ret_As(n->names), ret_As(n->values), ms < n->ms ? ms : n->ms);
}

static bool same_word(Str *a, const char *b) { return a->len == (i64)strlen(b) && !strncasecmp(a->d, b, a->len); }
static Str *as_find(struct As *a, Str *s) {
  for (i64 i = 0; i < a->len; i++) if (same_word(a->d[i], s->d)) return a->d[i];
  return 0;
}
static bool net_local(Str *origin) {
  static const char *here[] = { "://localhost:", "://127.0.0.1:", "://[::1]:" };
  const char *host = strstr(origin->d, "://");
  for (int i = 0; i < 3; i++) if (!strncmp(host, here[i], strlen(here[i]))) return 1;
  return 0;
}

/// Reads "scheme://host:port" out of a URL. libcurl later connects to the same parsed URL, so there
/// is no second reading of the text that could disagree with this one.
static Str *net_origin(void *u, const char **why) {
  char *part = 0, *scheme = 0, *host = 0, *port = 0;
  Str *s = 0;
  if (!curl.url_get(u, U_USER, &part, 0) || !curl.url_get(u, U_PASSWORD, &part, 0)) {
    *why = "a user name or password in a URL is refused; use a header";
  } else if (!curl.url_get(u, U_ZONEID, &part, 0)) {
    *why = "an address with a zone is refused";
  } else if (curl.url_get(u, U_SCHEME, &scheme, 0) || curl.url_get(u, U_HOST, &host, 0) ||
             curl.url_get(u, U_PORT, &port, U_DEFAULT_PORT)) {
    *why = "this is not a full URL, like `https://example.com/page`";
  } else if (strcmp(scheme, "https") && strcmp(scheme, "http")) {
    *why = "only `https` and `http` are supported";
  } else {
    i64 n = strlen(scheme) + strlen(host) + strlen(port) + 4;
    s = str_alloc(n);
    s->len = snprintf(s->d, n + 1, "%s://%s:%s", scheme, host, port);
    for (i64 i = 0; i < s->len; i++) if (s->d[i] >= 'A' && s->d[i] <= 'Z') s->d[i] += 32;
  }
  curl.free(part); curl.free(scheme); curl.free(host); curl.free(port);
  return s;
}
static bool net_parse(void *u, const char *text, i64 len, const char **why) {
  if (memchr(text, 0, len)) *why = "it contains a zero byte";
  else if (curl.url_set(u, U_URL, text, U_PATH_AS_IS)) *why = "this is not a full URL, like `https://example.com/page`";
  return !*why;
}
/// Says why this Net does not talk to an origin.
static const char *net_refuses(Net *n, Str *origin) {
  if (n->hosts) return as_find(n->hosts, origin) ? 0 : "this Net does not allow that host";
  if (strncmp(origin->d, "https:", 6) && !net_local(origin))
    return "plain `http` is refused; use `https`, or name it: `net.only(\"http://host\")`";
  return 0;
}

#define NO_CURL "this needs libcurl 7.63 or later, which is not installed"

/// The origin that `api.example.com` or `http://localhost:8080` stands for.
static Str *net_host(Str *name, const char **why) {
  if (!curl_handle) { *why = NO_CURL; return 0; }
  Str *https = str_new("https://", 8), *full = strstr(name->d, "://") ? ret_s(name) : str_join(2, (Str *[]){ https, name });
  void *u = curl.url();
  Str *origin = 0;
  char *path = 0, *query = 0, *fragment = 0;
  if (net_parse(u, full->d, full->len, why)) origin = net_origin(u, why);
  if (origin && ((!curl.url_get(u, U_PATH, &path, 0) && strcmp(path, "/")) || !curl.url_get(u, U_QUERY, &query, 0) ||
                 !curl.url_get(u, U_FRAGMENT, &fragment, 0))) {
    *why = "name a host, like `api.example.com`, not a page";
    rel_s(origin);
    origin = 0;
  }
  curl.free(path); curl.free(query); curl.free(fragment);
  curl.url_cleanup(u);
  rel_s(https);
  rel_s(full);
  return origin;
}
static Str *net_only(Net *n, Str *name, Net **out) {
  const char *why = 0;
  Str *origin = net_host(name, &why);
  if (origin && n->hosts) why = net_refuses(n, origin);
  if (why) {
    if (origin) rel_s(origin);
    return fs_error("only", name, why);
  }
  *out = net_new(As_push(As_new(1), origin), ret_As(n->names), ret_As(n->values), n->ms);
  return 0;
}
/// The `Net` for `main` when `--allow Net=host` limits it.
static Net *net_in(int count, const char **names) {
  Net *n = net_any();
  n->hosts = As_new(count);
  for (int i = 0; i < count; i++) {
    const char *why = 0;
    Str *name = str_new(names[i], strlen(names[i])), *origin = net_host(name, &why);
    if (why) trap(names[i], why);
    n->hosts = As_push(n->hosts, origin);
    rel_s(name);
  }
  return n;
}

/// Says why a request cannot have this header. Never looks at the value one byte at a time in a way
/// that shows, because it may be secret.
static const char *net_bad_header(Str *name, Str *value) {
  static const char *ours[] = { "host", "content-length", "transfer-encoding", "connection", "expect", "upgrade", "te", "trailer" };
  if (!name->len) return "a header needs a name";
  for (i64 i = 0; i < name->len; i++) {
    char c = name->d[i];
    if (!((c >= '0' && c <= '9') || ((c | 32) >= 'a' && (c | 32) <= 'z') || (c && strchr("!#$%&'*+-.^_`|~", c))))
      return "a header name has only letters, digits and `-`";
  }
  for (size_t i = 0; i < sizeof ours / sizeof *ours; i++) if (same_word(name, ours[i])) return "this header is set for you";
  if (!strncasecmp(name->d, "proxy-", 6)) return "this header is set for you";
  u64 bad = 0, ink = value->len == 0;
  for (i64 i = 0; i < value->len; i++) {
    unsigned char c = value->d[i];
    bad = hide(bad | (((u64)c - 32) >> 63 & (u64)(c != 9)) | (u64)(c == 127));
    ink = hide(ink | (32 - (u64)c) >> 63);
  }
  if (!ink && !bad) return "a header value cannot be only spaces";  // libcurl would drop it
  return bad ? "a header value cannot contain line breaks or control characters" : 0;
}
static Str *net_with_header(Net *n, Str *name, Str *value, Net **out) {
  const char *why = net_bad_header(name, value);
  if (!why && (!n->hosts || n->hosts->len != 1)) why = "first limit the Net to one host with `only`";
  if (!why && strncmp(n->hosts->d[0]->d, "https:", 6) && !net_local(n->hosts->d[0])) why = "this needs `https`";
  if (!why && as_find(n->names, name)) why = "this Net already has that header";
  if (why) return fs_error("with_header", name, why);
  struct As *names = As_new(n->names->len + 1), *values = As_new(n->names->len + 1);
  for (i64 i = 0; i < n->names->len; i++) {
    names = As_push(names, ret_s(n->names->d[i]));
    values = As_push(values, ret_s(n->values->d[i]));
  }
  // A copy, because marking it secret must not touch a string that someone else holds.
  Str *copy = str_new(value->d, value->len);
  str_mark(copy);
  *out = net_new(ret_As(n->hosts), As_push(names, ret_s(name)), As_push(values, copy), n->ms);
  return 0;
}

// What a test gave as replies, each as `net_raw` returns them or only an error, and the requests that took them:
// method, url, body, count, name, value, ...
static struct As **net_replies, *net_seen;
static i64 net_given, net_taken;
static void net_reply(Net *n, struct As *reply) {
  if (!testing) trap("Net.reply", "this only works in a test");
  net_replies = obj_grow(net_replies, size_of(0, net_given + 1, sizeof *net_replies));
  net_replies[net_given++] = ret_As(reply);
}
static struct As *net_sent(Net *n) { return net_seen ? ret_As(net_seen) : As_new(0); }

typedef struct Reply { Str *body; struct As *headers; i64 header_bytes; bool too_large; } Reply;
static size_t net_on_body(char *d, size_t each, size_t n, void *p) {
  Reply *r = p;
  n *= each;
  if (r->body->len + (i64)n > NET_MAX_BODY) { r->too_large = 1; return 0; }
  r->body = str_reserve(r->body, r->body->len + n);
  memcpy(r->body->d + r->body->len, d, n);
  r->body->len += n;
  r->body->d[r->body->len] = 0;
  return n;
}
static size_t net_on_header(char *d, size_t each, size_t n, void *p) {
  Reply *r = p;
  n *= each;
  if ((r->header_bytes += n) > 1 << 20) { r->too_large = 1; return 0; }
  if (n > 5 && !memcmp(d, "HTTP/", 5)) {
    // A new response starts; an earlier one was only "100 Continue" or the like.
    rel_As(r->headers);
    r->headers = As_new(16);
    return n;
  }
  char *colon = memchr(d, ':', n);
  if (!colon) return n;
  Str *name = str_new(d, colon - d), *value = str_new(colon + 1, d + n - colon - 1);
  r->headers = As_push(As_push(r->headers, str_lower(name)), str_trim(value));
  rel_s(name);
  rel_s(value);
  return n;
}

static Lines *net_line(Lines *lines, Str *name, Str *value) {
  // An empty value is written `name;`, because `name:` would remove the header.
  i64 n = name->len + value->len + 2;
  char *s = obj_alloc(n + 1);
  if (value->len) {
    memcpy(s, name->d, name->len);
    memcpy(s + name->len, ": ", 2);
    memcpy(s + name->len + 2, value->d, value->len + 1);
  } else {
    memcpy(s, name->d, name->len);
    memcpy(s + name->len, ";", 2);
  }
  Lines *l = curl.slist_append(lines, s);
  if (!l) trap("memory", "out of memory");
  wipe(s, n + 1);
  free(s);
  return l;
}

/// Stands for the network in a test. Returns why the request failed, or null.
static const char *net_pretend(Net *n, Str *method, Str *url, struct As *headers, Str *body, Reply *r, long *status) {
  if (net_taken == net_given) trap_str("Net", fs_error(method->d, url, "this test has no reply left for this; give one first with `net.reply(...)`"));
  struct As *all = net_seen ? net_seen : As_new(8), *reply = net_replies[net_taken++];
  all = As_push(As_push(all, ret_s(method)), ret_s(url));
  all = As_push(As_push(all, ret_s(body)), str_int(headers->len + 2 * n->names->len));
  for (i64 i = 0; i < headers->len; i++) all = As_push(all, i % 2 ? ret_s(headers->d[i]) : str_lower(headers->d[i]));
  for (i64 i = 0; i < n->names->len; i++) {
    // A copy: like the host it stands for, the test may see the value.
    all = As_push(As_push(all, str_lower(n->names->d[i])), str_new(n->values->d[i]->d, n->values->d[i]->len));
  }
  net_seen = all;
  if (reply->len == 1) return reply->d[0]->d;
  if (reply->d[1]->len > NET_MAX_BODY) return "the response is over 100 MB";
  *status = atol(reply->d[0]->d);
  rel_s(r->body);
  r->body = strcmp(method->d, "HEAD") ? ret_s(reply->d[1]) : str_alloc(0);
  rel_As(r->headers);
  r->headers = As_slice(reply, 2, reply->len);
  return 0;
}

/// One request, or several when it follows redirects. `headers` is name, value, name, value. The result is status, body, name, value, ...
static Str *net_raw(Net *n, Str *method, Str *url, struct As *headers, Str *body, bool follow, struct As **out) {
  static const char *methods[] = { "GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS" };
  const char *why = curl_handle ? "the method must be GET, HEAD, POST, PUT, PATCH, DELETE or OPTIONS" : NO_CURL;
  for (int i = 0; i < 7; i++) if (curl_handle && !strcmp(method->d, methods[i])) why = 0;
  bool head = !strcmp(method->d, "HEAD"), get = head || !strcmp(method->d, "GET");
  if (!why && get && body->len) why = "a GET or HEAD request has no body";
  bool typed = 0;
  for (i64 i = 0; i + 1 < headers->len && !why; i += 2) {
    why = net_bad_header(headers->d[i], headers->d[i + 1]);
    if (!why && as_find(n->names, headers->d[i])) why = "this Net sets one of these headers itself";
    typed |= same_word(headers->d[i], "content-type");
  }
  if (why) return fs_error(method->d, url, why);

  char message[256] = "", *next = 0, *full = 0;
  long status = 0;
  void *u = curl.url();
  Str *origin = 0;
  Reply r = { str_alloc(0), As_new(16) };
  if (net_parse(u, url->d, url->len, &why)) origin = net_origin(u, &why);
  i64 end = clock_ticks() / 1000000 + n->ms;  // for all redirects together
  for (int hops = 0; !why; hops++) {
    if ((why = net_refuses(n, origin))) break;
    i64 left = end - clock_ticks() / 1000000;
    if (left <= 0) { why = "it took too long"; break; }
    if (testing) {
      Str *here = hops && !curl.url_get(u, U_URL, &full, 0) ? str_new(full, strlen(full)) : ret_s(url);
      curl.free(full);
      full = 0;
      why = net_pretend(n, method, here, headers, body, &r, &status);
      rel_s(here);
      Str *to = 0;
      for (i64 i = 0; i < r.headers->len; i += 2) if (same_word(r.headers->d[i], "location")) to = r.headers->d[i + 1];
      next = to && to->len ? to->d : 0;
      goto answered;
    }
    Lines *lines = 0;
    for (i64 i = 0; i + 1 < headers->len; i += 2) lines = net_line(lines, headers->d[i], headers->d[i + 1]);
    for (i64 i = 0; i < n->names->len; i++) lines = net_line(lines, n->names->d[i], n->values->d[i]);
    lines = curl.slist_append(lines, "Expect:");
    if (!typed) lines = curl.slist_append(lines, "Content-Type:");
    curl.easy_reset(curl_handle);
    #define SET(k, v) if (curl.easy_setopt(curl_handle, k, v)) why = NO_CURL;
    SET(C_CURLU, u) SET(C_HTTPHEADER, lines) SET(C_ERRORBUFFER, message)
    SET(C_WRITEFUNCTION, net_on_body) SET(C_WRITEDATA, &r) SET(C_HEADERFUNCTION, net_on_header) SET(C_HEADERDATA, &r)
    SET(C_PROTOCOLS, 3L) SET(C_SSLVERSION, 6L) SET(C_NOSIGNAL, 1L) SET(C_SUPPRESS_CONNECT_HEADERS, 1L)
    SET(C_CONNECTTIMEOUT_MS, 20000L) SET(C_TIMEOUT_MS, (long)left) SET(C_USERAGENT, "sotto") SET(C_ACCEPT_ENCODING, "")
    if (net_local(origin)) { SET(C_NOPROXY, "*") }
    if (head) { SET(C_NOBODY, 1L) }
    if (!get) { SET(C_POSTFIELDSIZE_LARGE, (int64_t)body->len) SET(C_POSTFIELDS, body->d) SET(C_CUSTOMREQUEST, method->d) }
    int code = 0;
    if (!why) {
      void (*pipe)(int) = signal(SIGPIPE, SIG_IGN);
      code = curl.easy_perform(curl_handle);
      signal(SIGPIPE, pipe);
    }
    for (Lines *l = lines; l; l = l->next) wipe(l->data, strlen(l->data));
    curl.slist_free_all(lines);
    curl.easy_getinfo(curl_handle, I_RESPONSE_CODE, &status);
    if (r.too_large) why = "the response is over 100 MB";
    else if (code) why = message[0] ? message : curl.easy_strerror(code);
    curl.easy_getinfo(curl_handle, I_REDIRECT_URL, &next);
  answered:
    if (why || !follow || !(status == 301 || status == 302 || status == 303 || status == 307 || status == 308)) break;
    if (!next) break;
    if (hops == NET_MAX_REDIRECTS) { why = "too many redirects"; break; }
    if (!net_parse(u, next, strlen(next), &why)) break;
    Str *to = net_origin(u, &why);
    if (!to) break;
    if (!strncmp(origin->d, "https:", 6) && strncmp(to->d, "https:", 6)) why = "it redirects from `https` to plain `http`";
    else if (net_refuses(n, to)) why = "it redirects to a host that this Net does not allow";
    rel_s(origin);
    origin = to;
    rel_s(r.body);
    r.body = str_alloc(0);
    r.header_bytes = 0;
  }
  Str *err = why ? fs_error(method->d, url, why) : 0;
  if (!err) {
    struct As *a = As_push(As_push(As_new(r.headers->len + 2), str_int(status)), ret_s(r.body));
    for (i64 i = 0; i < r.headers->len; i++) a = As_push(a, ret_s(r.headers->d[i]));
    *out = a;
  }
  rel_s(r.body);
  rel_As(r.headers);
  if (origin) rel_s(origin);
  curl.url_cleanup(u);
  return err;
}
