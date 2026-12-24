#include <stdio.h>
#include <stdlib.h>
typedef struct T { struct T *l, *r; } T;
static T *build(int d) { T *t = malloc(sizeof *t); t->l = d ? build(d - 1) : 0; t->r = d ? build(d - 1) : 0; return t; }
static long count(T *t) { return t ? 1 + count(t->l) + count(t->r) : 0; }
static void drop(T *t) { if (t) { drop(t->l); drop(t->r); free(t); } }
int main(void) { long s = 0; for (int i = 0; i < 100; i++) { T *t = build(16); s += count(t); drop(t); } printf("%ld\n", s); }
