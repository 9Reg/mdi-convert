/* Edge track 1: the one-component page's key (16 levels) as an ordered dither of the render: for each cell size nx x ny, the best threshold
 * per cell position (one for all levels, v / 17's fraction) and how many pixels it explains. cc -O3 -o dith dith.c ; dith <media dir> */
#include "ptcfull.h"
int main(int ac, char **av) {
    char m[999], k[999]; sprintf(m, "%s/sample-mdi-34718+34720-4.mdi", av[1]); sprintf(k, "%s/mdi2tif/sample-mdi-34718+34720-4.tif", av[1]);
    Page q; int W, H, spp, hp, wp; decode(m, 7, &q); u8 *K = key(k, 7, &W, &H, &spp); I *p = plane(&q, 0, &hp, &wp); u8 *v = malloc((size_t)W * H);
    long near2 = 0, eq = 0, hist[256] = {0};
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) { int g = (int)((p[(size_t)(H - 1 - y) * wp + x] + 1024) >> 11 >> 8) + 128; g = g < 0 ? 0 : g > 255 ? 255 : g; v[(size_t)y * W + x] = g; int key = K[(size_t)y * W + x]; hist[g]++; near2 += key / 17 == g / 17 || key / 17 == g / 17 + (g % 17 > 0); eq += key == g; }
    printf("px %ld, key one of the two levels around the render %ld, render values used %d\n", (long)W * H, near2, ({int c = 0; for (int i = 0; i < 256; i++) c += hist[i] > 0; c;}));
    long n[256] = {0}, sk[256] = {0}, lv[256] = {0}; double dm = 0, dd = 0; long bl = 0;
    for (size_t i = 0; i < (size_t)W * H; i++) { n[v[i]]++; sk[v[i]] += K[i]; lv[K[i]]++; }
    printf("key values: "); for (int g = 0; g < 256; g++) if (lv[g]) printf("%d ", g);
    printf("\nmean of the key less render, by render value (every 17): "); for (int g = 0; g < 256; g += 17) printf("%d:%+.2f ", g, n[g] ? (double)sk[g] / n[g] - g : 0.);
    double worst = 0; int wg = 0; for (int g = 0; g < 256; g++) if (n[g] > 5000) { double d = fabs((double)sk[g] / n[g] - g); if (d > worst) worst = d, wg = g; }
    printf("\nworst of the values with > 5000 px: %.2f at %d\n", worst, wg);
    for (int y = 0; y + 16 <= H; y += 16) for (int x = 0; x + 16 <= W; x += 16) { long d = 0; for (int j = 0; j < 256; j++) { size_t i = (size_t)(y + j / 16) * W + x + j % 16; d += K[i] - v[i]; } dm += d / 256.; dd += d / 256. * (d / 256.); bl++; }
    printf("16 x 16 block means, key less render: mean %.3f, sd %.3f, %ld blocks\n", dm / bl, sqrt(dd / bl - dm / bl * dm / bl), bl);
    int S[][2] = {{1,1},{2,2},{3,3},{4,4},{5,5},{6,6},{8,8},{16,16},{32,32},{64,64},{16,8},{8,16},{10,10},{12,12},{7,7},{17,17},{91,91},{128,128}};
    for (unsigned s = 0; s < sizeof S / sizeof *S; s++) {
        int nx = S[s][0], ny = S[s][1]; long ok = 0; static long (*h)[17][2]; h = calloc((size_t)nx * ny, sizeof *h);
        for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) { size_t i = (size_t)y * W + x; int g = v[i], lo = g / 17, f = g % 17; if (K[i] / 17 == lo) h[(y % ny) * nx + x % nx][f][0]++; else if (f && K[i] / 17 == lo + 1) h[(y % ny) * nx + x % nx][f][1]++; }
        for (int c = 0; c < nx * ny; c++) { long best = 0; for (int t = 1; t <= 17; t++) { long o = 0; for (int f = 0; f < 17; f++) o += h[c][f][f >= t]; if (o > best) best = o; } ok += best; }
        printf("cell %d x %d: %.3f%%\n", nx, ny, 100. * ok / ((double)W * H)); free(h);
    }
}
