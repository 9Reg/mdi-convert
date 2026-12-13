/* Boxes against a page of dark pixels (g[y * W + x] = 1 dark). Boxes file: lines "cat x0 y0 x1 y1" in page pixels, x1 and y1 exclusive.
 * Prints per category: boxes, area, dark pixels, boxes with no dark pixel; for category 0 the offset of the first dark column or row seen
 * from 6 outside each edge (6 = exactly on the edge); the page's dark pixels, and those inside category 0. Counts only. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static void score(const unsigned char *g, long W, long H, const char *boxes) {
    unsigned *I = calloc((W + 1) * (H + 1), 4); unsigned char *cov = calloc(W * H, 1); long dark = 0, incov = 0;
    for (long y = 0; y < H; y++) for (long x = 0, r = 0; x < W; x++) { r += g[y * W + x]; I[(y + 1) * (W + 1) + x + 1] = I[y * (W + 1) + x + 1] + r; }
    long n[16] = {0}, ar[16] = {0}, dk[16] = {0}, em[16] = {0}, e[4][14] = {{0}};
    FILE *f = fopen(boxes, "r"); int c; long a, b, p, q; if (!f) exit(2);
    #define SUM(x0, y0, x1, y1) ((long)I[(y1) * (W + 1) + (x1)] - I[(y0) * (W + 1) + (x1)] - I[(y1) * (W + 1) + (x0)] + I[(y0) * (W + 1) + (x0)])
    #define CL(v, m) ((v) < 0 ? 0 : (v) > (m) ? (m) : (v))
    while (fscanf(f, "%d %ld %ld %ld %ld", &c, &a, &b, &p, &q) == 5) {
        a = CL(a, W); p = CL(p, W); b = CL(b, H); q = CL(q, H); if (p <= a || q <= b || c < 0 || c > 15) continue;
        long s = SUM(a, b, p, q); n[c]++; ar[c] += (p - a) * (q - b); dk[c] += s; em[c] += s == 0;
        if (c == 0) {
            for (long y = b; y < q; y++) memset(cov + y * W + a, 1, p - a);
            int k; long t;
            for (k = 0; k < 13; k++) { t = a - 6 + k; if (t >= 0 && t < W && SUM(t, b, t + 1, q)) break; } e[0][k]++;
            for (k = 0; k < 13; k++) { t = p - 1 + 6 - k; if (t >= 0 && t < W && SUM(t, b, t + 1, q)) break; } e[1][k]++;
            for (k = 0; k < 13; k++) { t = b - 6 + k; if (t >= 0 && t < H && SUM(a, t, p, t + 1)) break; } e[2][k]++;
            for (k = 0; k < 13; k++) { t = q - 1 + 6 - k; if (t >= 0 && t < H && SUM(a, t, p, t + 1)) break; } e[3][k]++;
        }
    }
    fclose(f);
    for (long i = 0; i < W * H; i++) { dark += g[i]; incov += g[i] & cov[i]; }
    printf("page %ld %ld %ld\n", W * H, dark, incov);
    for (c = 0; c < 16; c++) if (n[c]) printf("cat%d %ld %ld %ld %ld\n", c, n[c], ar[c], dk[c], em[c]);
    for (int i = 0; i < 4; i++) { printf("edge%d", i); for (int k = 0; k < 14; k++) printf(" %ld", e[i][k]); printf("\n"); }
    free(I); free(cov);
}
