/* Draws a page's marks over the page and compares every pixel with the converter's key. cc -O3 -o render render.c -lm ; render <marksin.py file>...
 * Controls (environment): EY 0.0064 highlighter y shift, OFF 1 outline rounding (1 = up), NC 12 points of the round tip, MIN 1 least tip side. */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef uint8_t u8;
static double P(const char *n, double d) { char *e = getenv(n); return e ? atof(e) : d; }
static int n255(int a) { return (2 * a + 255) / 510; }
static int W, H, NC; static uint32_t *m; static double OFF;
/* ball tip: polygons in 1/16 px, vertices rounded up; 8 x 4 samples a pixel on x = k/8, y = k/4, left and top edges in */
static long r16(double v) { return (long)floor(v * 16 + OFF - (OFF == 1 ? 1e-9 : 0)); }
static void fill(const long (*p)[2], int n, int sx, int sy, int px, int py) { /* even-odd, samples at multiples of sx, sy; px x py samples a pixel */
    long y0 = p[0][1], y1 = y0; for (int i = 1; i < n; i++) { if (p[i][1] < y0) y0 = p[i][1]; if (p[i][1] > y1) y1 = p[i][1]; }
    for (long y = (y0 + sy * 1000000l + sy - 1) / sy * sy - sy * 1000000l; y < y1; y += sy) {
        if (y < 0 || y >= (long)sy * py * H) continue;
        long xs[64]; int c = 0;
        for (int i = 0; i < n; i++) {
            const long *a = p[i], *b = p[(i + 1) % n]; if (a[1] == b[1]) continue;
            if (a[1] > b[1]) { const long *t = a; a = b; b = t; }
            if (y < a[1] || y >= b[1] || c > 60) continue;
            long num = (b[0] - a[0]) * (y - a[1]), den = b[1] - a[1], q = num / den; if (num % den > 0) q++;
            q += a[0]; xs[c++] = q > 0 ? (q + sx - 1) / sx : 0;
        }
        for (int i = 0; i < c; i++) for (int j = i + 1; j < c; j++) if (xs[j] < xs[i]) { long t = xs[i]; xs[i] = xs[j]; xs[j] = t; }
        for (int i = 0; i + 1 < c; i += 2) for (long x = xs[i]; x < xs[i + 1] && x < (long)px * W; x++) m[y / sy / py * W + x / px] |= 1u << (x % px + px * (y / sy % py));
    }
}
static void ball(const double *p, const double *q, double r) {
    double dx = q[0] - p[0], dy = q[1] - p[1], L = hypot(dx, dy); long v[64][2];
    if (L > 0) { double nx = -dy / L * r, ny = dx / L * r; long w[4][2] = {{r16(p[0] + nx), r16(p[1] + ny)}, {r16(q[0] + nx), r16(q[1] + ny)}, {r16(q[0] - nx), r16(q[1] - ny)}, {r16(p[0] - nx), r16(p[1] - ny)}}; fill((const long (*)[2])w, 4, 2, 4, 8, 4); }
    for (int e = 0; e < 2; e++) { const double *c = e ? q : p; for (int i = 0; i < NC; i++) { double t = 2 * M_PI * i / NC; v[i][0] = r16(c[0] + r * cos(t)); v[i][1] = r16(c[1] + r * sin(t)); } fill((const long (*)[2])v, NC, 2, 4, 8, 4); }
}
/* rectangle tip: vertices rounded to whole pixels, hull of the two rectangles, GDI's rule (a pixel is in when left <= x < right, top <= y < bottom) */
static int cmp(const void *a, const void *b) { const long *p = a, *q = b; return p[0] != q[0] ? (p[0] > q[0]) - (p[0] < q[0]) : (p[1] > q[1]) - (p[1] < q[1]); }
static void hull(long (*p)[2], int n) {
    long h[32][2]; int k = 0; qsort(p, n, sizeof *p, cmp);
    for (int s = 0; s < 2; s++) { int b = k; for (int j = 0; j < n; j++) { long *c = p[s ? n - 1 - j : j];
        while (k - b > 1 && (h[k - 1][0] - h[k - 2][0]) * (c[1] - h[k - 2][1]) - (h[k - 1][1] - h[k - 2][1]) * (c[0] - h[k - 2][0]) <= 0) k--;
        h[k][0] = c[0]; h[k][1] = c[1]; k++; } k--; }
    fill((const long (*)[2])h, k, 1, 1, 1, 1);
}
int main(int ac, char **av) {
    double EY = P("EY", .0064), MIN = P("MIN", 1); NC = P("NC", 12); OFF = P("OFF", 1); long T[4] = {0};
    for (int a = 1; a < ac; a++) {
        FILE *f = fopen(av[a], "rb"); uint32_t h[3]; fread(h, 4, 3, f); W = h[0]; H = h[1]; int n = h[2];
        struct { uint32_t kind, n, c, rop; double w, h, *p; } *st = calloc(n, sizeof *st);
        for (int i = 0; i < n; i++) { fread(&st[i].kind, 4, 4, f); fread(&st[i].w, 8, 2, f); st[i].p = malloc(16 * st[i].n); fread(st[i].p, 16, st[i].n, f); }
        long N = 3l * W * H; u8 *u = malloc(N), *k = malloc(N), *o = malloc(N); fread(u, 1, N, f); fread(k, 1, N, f); fclose(f); memcpy(o, u, N); m = calloc((long)W * H, 4); int hl = 0, pen = 0, box = 0;
        for (int i = 0; i < n; i++) {
            double w = st[i].w, t = st[i].h, *p = st[i].p; int and = st[i].rop == 9;
            if (st[i].kind) { box++; for (long y = floor(p[1] + .5); y < floor(p[3] + .5); y++) for (long x = floor(p[0] + .5); x < floor(p[2] + .5); x++) m[y * W + x] = 1; }
            else for (uint32_t j = 0; j < (st[i].n > 1 ? st[i].n - 1 : 1); j++) {
                double *q = st[i].n > 1 ? p + 2 * j + 2 : p, *s = p + 2 * j;
                if (and) { double w2 = fmax(w, MIN) / 2, h2 = fmax(t, MIN) / 2; long v[8][2]; for (int e = 0; e < 8; e++) { double *c = e & 4 ? q : s; v[e][0] = floor(c[0] + (e & 1 ? w2 : -w2) + .5); v[e][1] = floor(c[1] + (e & 2 ? h2 : -h2) + .5 + EY); } hull(v, 8); }
                else { double A[2] = {s[0] + .5, s[1] + .5}, B[2] = {q[0] + .5, q[1] + .5}; ball(A, B, w / 2); }
            }
            hl += !st[i].kind && and; pen += !st[i].kind && !and;
            for (long x = 0; x < (long)W * H; x++) if (m[x]) { int al = st[i].kind ? 255 : and ? 0 : (2 * __builtin_popcount(m[x]) * 255 + 32) / 64; m[x] = 0;
                for (int z = 0; z < 3; z++) { int C = st[i].c >> 8 * z & 255, d = o[3 * x + z]; o[3 * x + z] = !st[i].kind && and ? d & C : n255(C * al) + n255(d * (255 - al)); } }
            free(p);
        }
        long mk = 0, w[4] = {0}, se = 0;
        for (long i = 0; i < (long)W * H; i++) { int ku = memcmp(k + 3 * i, u + 3 * i, 3) != 0, e = 0; if (!ku && !memcmp(o + 3 * i, u + 3 * i, 3)) continue; mk += ku;
            for (int z = 0; z < 3; z++) { int d = abs(o[3 * i + z] - k[3 * i + z]); if (d > e) e = d; } w[0] += e > 0; w[1] += e > 8; w[2] += e > 24; w[3] += e > 100; se += e; }
        printf("%-12s highlighter %d pen %d filled text box %d: mark px %ld wrong %ld, by >8 %ld, >24 %ld, >100 %ld; mean error %.3f of 255\n", strrchr(av[a], '/') ? strrchr(av[a], '/') + 1 : av[a], hl, pen, box, mk, w[0], w[1], w[2], w[3], mk ? (double)se / mk : 0);
        T[0] += mk; T[1] += w[0]; T[2] += w[2]; T[3] += se; free(u); free(k); free(o); free(m); free(st);
    }
    printf("all: mark px %ld wrong %ld, by more than 24 %ld, mean error %.4f of 255\n", T[0], T[1], T[2], T[0] ? (double)T[3] / T[0] : 0);
}
