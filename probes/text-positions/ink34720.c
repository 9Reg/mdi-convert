/* cc -O3 -I ../ptc-34720 -o ink34720 ink34720.c ; ink34720 <mdi> <page> <boxes>. The page as ptcfull.c renders it, dark = G under 128 (OTSU=1: under the page's own threshold). */
#include "ptcfull.h"
#include "score.h"
int main(int ac, char **av) {
    Page q; if (ac < 4 || !decode(av[1], atoi(av[2]), &q)) { printf("refused\n"); return 1; }
    int hp, wp[3]; int32_t *V[3]; int W = q.W, H = q.H; VF = 1;
    for (int c = 0; c < 3; c++) { I *p = plane(&q, c, &hp, &wp[c]); V[c] = malloc(4l * hp * wp[c]); for (long i = 0; i < (long)hp * wp[c]; i++) V[c][i] = (p[i] + 1024) >> 11; free(p); }
    unsigned char *g = malloc((size_t)W * H); int last = W / 2 - 1;
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) {
        long r = H - 1 - y; int j = x / 2, i = x & 1 ? j + 1 : j - 1; if (i < 0) i = 0; if (i > last) i = last; if (j > last) j = last;
        const int32_t *v2 = V[2] + r * wp[2]; int gg = (3 * v2[j] + v2[i] + 2) >> 2, v = ((V[0][r * wp[0] + x] + gg) >> 8) + 128;
        g[(size_t)y * W + x] = v < 0 ? 0 : v > 255 ? 255 : v;
    }
    int thr = 128; /* OTSU=1 in the environment: the threshold that splits the page's values best, instead of 128 */
    if (getenv("OTSU")) {
        double h[256] = {0}, tot = 0, sum = 0, w = 0, m = 0, best = -1; size_t N = (size_t)W * H;
        for (size_t i = 0; i < N; i++) h[g[i]]++;
        for (int i = 0; i < 256; i++) { tot += h[i]; sum += i * h[i]; }
        for (int i = 0; i < 255; i++) { w += h[i]; m += i * h[i]; if (w == 0 || w == tot) continue; double d = m / w - (sum - m) / (tot - w), b = w * (tot - w) * d * d; if (b > best) best = b, thr = i + 1; }
    }
    for (size_t i = 0; i < (size_t)W * H; i++) g[i] = g[i] < thr;
    score(g, W, H, av[3]); return 0;
}
