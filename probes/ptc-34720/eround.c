/* Edge track 1: the inner rounding by coordinate descent on whole pages. Every operation of every pass can be rounded to a grain. Arithmetic: integers with FB fraction bits,
 * unnormalised (no / 2 at a pass's end: level 2's result is 4 x, level 1's 4 x). Ops of a pass: r3 = c3 / 2, r1 = c1 / 2, u5 = 5/4 (U + V), x3 = X3 / 2, x1 = X1 / 2, end = the pass's four results.
 * An op's value: 0 exact, else 1 + 4 (g + 3) + mode: grain 2^g units, mode 0 floor, 1 ceil, 2 nearest, 3 nearest with ties down.
 * cc -O3 -o eround eround.c -lm ; eround <media> <pages...> ; env VEC=24 comma separated op values (level 2 pass 1, pass 2, level 1 pass 1, pass 2), VF pass order (bit 1 level 2, bit 0 level 1; 1 = vertical first), GO=n sweeps of descent, B0 NB crop */
#include "ptcfull.h"
#include <unistd.h>
#include <sys/wait.h>
#define FB 22
typedef int64_t I;
typedef struct { I add[6], mask[6]; int form; } Ops;
static void mk(const int *v, Ops *o) { for (int i = 0; i < 6; i++) { if (!v[i]) { o->add[i] = 0; o->mask[i] = -1; continue; } int g = FB + (v[i] - 1) / 4 - 3, m = (v[i] - 1) % 4; I u = (I)1 << g; o->mask[i] = ~(u - 1); o->add[i] = m == 0 ? 0 : m == 1 ? u - 1 : m == 2 ? u / 2 : u / 2 - 1; } }
#define R(k, x) (((x) + o->add[k]) & o->mask[k])
static void ipass(const I *in, I *out, int nblk, ptrdiff_t st, int rep, ptrdiff_t rs, const Ops *op) {
    Ops o_ = *op; const Ops *o = &o_;
    for (int k = 0; k + 1 < nblk; k++) for (int r = 0; r < rep; r++) {
        const I *L = in + 4 * k * st + r * rs, *Q = L + 4 * st; I *d = out + (4 * k + 2) * st + r * rs;
        I U = Q[0] + (Q[st] + R(0, Q[3 * st] >> 1)), V = L[0] - (L[st] + R(0, L[3 * st] >> 1)), C = Q[2 * st] + (Q[3 * st] - R(1, Q[st] >> 1)), S = L[2 * st] - (L[3 * st] - R(1, L[st] >> 1));
        I s = U + V, X0 = o->form == 0 ? R(2, s + (s >> 2)) : o->form == 1 ? R(2, U + (U >> 2)) + R(2, V + (V >> 2)) : 2 * R(2, (s + (s >> 2)) >> 1), X1 = U - V, X2 = C + S, X3 = C - S, a = X0 + X2, b = X0 - X2, c = X1 + R(3, X3 >> 1), e = R(4, X1 >> 1) - X3;
        d[0] = R(5, a - c); d[st] = R(5, b - e); d[2 * st] = R(5, b + e); d[3 * st] = R(5, a + c);
    }
    for (int r = 0; r < rep; r++) for (int z = 0; z < 2; z++) {
        ptrdiff_t of = r * rs + (z ? (4 * (ptrdiff_t)nblk - 4) * st : 0); const I *p = in + of; I *q = out + of + (z ? 2 * st : 0), o1 = p[st] + R(0, p[3 * st] >> 1), o3 = p[3 * st] - R(1, p[st] >> 1), U = 2 * (z ? p[0] - o1 : p[0] + o1), C = 2 * (z ? p[2 * st] - o3 : p[2 * st] + o3);
        U = R(2, U + (U >> 2)); q[0] = R(5, U + C); q[st] = R(5, U - C);
    }
}
typedef struct { Page q; u8 *K; int b0, nb, full; char name[99]; } Pg;
static I *iplane(const Pg *g, int c, const Ops *op, int vf, int *Hp, int *Wp) {
    const Page *q = &g->q; int nb = g->nb, m = q->mw[c], h4 = 4 * nb, w4 = 4 * m, h = 16 * nb, w = 16 * m; I qs = (I)floor(q->hdr * .16 + .5) << FB, hs = (I)q->hdr << FB; *Hp = h; *Wp = w;
    I *D = malloc(8l * h4 * w4), *t = malloc(8l * h * w), *P = malloc(8l * h * w);
    for (int b = 0; b < nb; b++) for (int k = 0; k < m; k++) for (int i = 0; i < 16; i++) D[(size_t)(4 * b + i / 4) * w4 + 4 * k + i % 4] = q->A[c][((size_t)(b + g->b0) * m + k) * 16 + i] * qs;
    if (vf & 2) { ipass(D, t, h4 / 4, w4, w4, 1, op); ipass(t, D, w4 / 4, 1, h4, w4, op + 1); } else { ipass(D, t, w4 / 4, 1, h4, w4, op); ipass(t, D, h4 / 4, w4, w4, 1, op + 1); }
    const int32_t *pp = q->P[c] + (size_t)g->b0 * 256 * m; for (size_t i = 0; i < (size_t)h * w; i++) P[i] = pp[i] * hs;
    for (int y = 0; y < h4; y++) for (int x = 0; x < w4; x++) P[(size_t)4 * y * w + 4 * x] = D[(size_t)y * w4 + x] >> 2;
    if (vf & 1) { ipass(P, t, h / 4, w, w, 1, op + 2); ipass(t, P, w / 4, 1, h, w, op + 3); } else { ipass(P, t, w / 4, 1, h, w, op + 2); ipass(t, P, h / 4, w, w, 1, op + 3); }
    free(D); free(t); return P;
}
static long eval(const Pg *g, const Ops *op, int vf) {
    I *V[3]; int hp, wp[3]; long wrong = 0;
    for (int c = 0; c < 3; c++) { if (c && g->q.comps == 1) { V[c] = calloc(8l * hp, wp[0]); wp[c] = wp[0]; continue; } V[c] = iplane(g, c, op, vf, &hp, &wp[c]); for (long i = 0; i < (long)hp * wp[c]; i++) V[c][i] = (V[c][i] + ((I)256 << FB)) >> (FB + 9); }
    int W = g->q.W, H = g->q.H, n = W / 2 - 1;
    for (int r = g->full ? 0 : 32; r < hp - (g->full ? 0 : 32); r++) {
        int y = H - 1 - (r + 16 * g->b0); if (y < 0) break; const I *v0 = V[0] + (size_t)r * wp[0], *v1 = V[1] + (size_t)r * wp[1], *v2 = V[2] + (size_t)r * wp[2]; const u8 *k = g->K + (size_t)y * W * 3;
        for (int x = 0; x < W; x++, k += 3) {
            int j = x / 2, i = x & 1 ? j + 1 : j - 1; if (i < 0) i = 0; if (i > n) i = n; if (j > n) j = n;
            int o = (3 * v1[j] + v1[i] + 2) >> 2, gg = (3 * v2[j] + v2[i] + 2) >> 2, Y = v0[x], a = ((Y + o - gg) >> 8) + 128, b = ((Y + gg) >> 8) + 128, c = ((Y - o - gg) >> 8) + 128;
            a = a < 0 ? 0 : a > 255 ? 255 : a; b = b < 0 ? 0 : b > 255 ? 255 : b; c = c < 0 ? 0 : c > 255 ? 255 : c; wrong += a != k[0] || b != k[1] || c != k[2];
        }
    }
    for (int c = 0; c < 3; c++) free(V[c]);
    return wrong;
}
#define NV 28
typedef struct { int v[NV]; int vf; long e[16], tot; } Cand;
static int np; static Pg G[128];
static void run(Cand *c) { Ops op[4]; for (int i = 0; i < 4; i++) { mk(c->v + 6 * i, op + i); op[i].form = c->v[24 + i]; } c->tot = 0; for (int i = 0; i < np; i++) { long e = eval(G + i, op, c->vf); if (i < 16) c->e[i] = e; c->tot += e; } }
static void batch(Cand *c, int n, int par) {
    int fd[16][2]; if (par > n) par = n;
    for (int w = 0; w < par; w++) { pipe(fd[w]); if (!fork()) { for (int i = w; i < n; i += par) { run(c + i); write(fd[w][1], c + i, sizeof *c); } _exit(0); } close(fd[w][1]); }
    for (int w = 0; w < par; w++) { for (int i = w; i < n; i += par) read(fd[w][0], c + i, sizeof *c); close(fd[w][0]); }
    while (wait(0) > 0);
}
static void show(const char *t, const Cand *c) { printf("%-28s %5ld [", t, c->tot); for (int i = 0; i < np && i < 16; i++) printf(" %ld", c->e[i]); printf(" ] VF=%d VEC=", c->vf); for (int i = 0; i < NV; i++) printf("%d%s", c->v[i], i < NV - 1 ? (i % 6 == 5 ? ", " : ",") : "\n"); fflush(stdout); }
int main(int ac, char **av) {
    int B0 = getenv("B0") ? atoi(getenv("B0")) : 0, NB = getenv("NB") ? atoi(getenv("NB")) : 9999;
    for (int a = 2; a < ac; a++) { char *col = strrchr(av[a], ':'); *col = 0; char m[999], k[999]; sprintf(m, "%s/%s.mdi", av[1], av[a]); sprintf(k, "%s/mdi2tif/%s.tif", av[1], av[a]);
        for (char *s = strtok(col + 1, ","); s; s = strtok(0, ",")) { Pg *g = G + np; int W, H, spp; if (!decode(m, atoi(s), &g->q)) continue; g->K = key(k, atoi(s), &W, &H, &spp); if (!g->K || spp != 3) continue; g->b0 = B0 < g->q.nb ? B0 : 0; g->nb = g->q.nb - g->b0 < NB ? g->q.nb - g->b0 : NB; g->full = g->nb == g->q.nb; snprintf(g->name, 99, "%s:%s", av[a], s); np++; } }
    Cand b; memset(&b, 0, sizeof b); b.vf = getenv("VF") ? atoi(getenv("VF")) : 1;
    if (getenv("VEC")) { char *p = getenv("VEC"); for (int i = 0; i < NV; i++) { b.v[i] = strtol(p, &p, 10); while (*p == ',' || *p == ' ') p++; } }
    if (getenv("SETS")) { Cand *c = calloc(4096, sizeof b); int n = 0; char line[999]; FILE *f = fopen(getenv("SETS"), "r"); while (fgets(line, 999, f)) { c[n].vf = b.vf; char *p = line; for (int i = 0; i < NV; i++) { c[n].v[i] = strtol(p, &p, 10); while (*p == ',' || *p == ' ') p++; } n++; } batch(c, n, 8); for (int i = 0; i < n; i++) show("set", c + i); return 0; }
    batch(&b, 1, 1); show("start", &b);
    int sw = getenv("GO") ? atoi(getenv("GO")) : 0; int vals[] = {0, 1+8, 2+8, 3+8, 4+8, 1+12, 2+12, 3+12, 4+12, 1+16, 2+16, 3+16, 4+16, 1+4, 2+4, 3+4, 1+20, 3+20}; int nv = sizeof vals / sizeof *vals;
    for (int s = 0; s < sw; s++) { int imp = 0;
        for (int k = 0; k < NV; k++) { Cand c[32]; int n = 0; for (int j = 0; j < (k < 24 ? nv : 3); j++) { int x = k < 24 ? vals[j] : j; if (x == b.v[k]) continue; c[n] = b; c[n++].v[k] = x; } batch(c, n, 9); int bi = -1; for (int j = 0; j < n; j++) if (c[j].tot < (bi < 0 ? b.tot : c[bi].tot)) bi = j; if (bi >= 0) { b = c[bi]; imp = 1; char t[40]; sprintf(t, "pass %d op %d", k < 24 ? k / 6 : k - 24, k < 24 ? k % 6 : -1); show(t, &b); } }
        if (!imp) break; }
}
