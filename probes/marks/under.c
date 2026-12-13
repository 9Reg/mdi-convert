/* A marked 34720 page without its marks, against the converter's key. cc -O3 -o under under.c
 * under <mdi> <key.tif> <page> <out.rgb> <out.diff>: the decoded page as RGB (the rules of probes/ptc-34720/ptcfull.c), and one record of 14 bytes per
 * pixel that differs from the key: u32 x, u32 y, page r g b, key r g b. Prints counts. */
#include "../ptc-34720/ptcfull.h"
int main(int ac, char **av) {
    Page q; int W, H, spp, hp, wp[3]; if (ac < 6 || !decode(av[1], atoi(av[3]), &q)) return 1;
    u8 *K = key(av[2], atoi(av[3]), &W, &H, &spp); if (!K || W != q.W || H != q.H || spp != 3) return printf("no key\n"), 1;
    int32_t *V[3]; for (int c = 0; c < 3; c++) { I *p = plane(&q, c, &hp, &wp[c]); V[c] = malloc(4l * hp * wp[c]); for (long i = 0; i < (long)hp * wp[c]; i++) V[c][i] = (p[i] + 1024) >> 11; free(p); }
    u8 *O = malloc(3l * W * H); FILE *d = fopen(av[5], "wb"); long nd = 0; int last = W / 2 - 1;
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) {
        long r = H - 1 - y; int j = x / 2, i = x & 1 ? j + 1 : j - 1; if (i < 0) i = 0; if (i > last) i = last; if (j > last) j = last;
        const int32_t *v1 = V[1] + r * wp[1], *v2 = V[2] + r * wp[2]; int o = (3 * v1[j] + v1[i] + 2) >> 2, g = (3 * v2[j] + v2[i] + 2) >> 2, Y = V[0][r * wp[0] + x], R[3] = {Y + o - g, Y + g, Y - o - g};
        size_t at = ((size_t)y * W + x) * 3; for (int c = 0; c < 3; c++) { int v = (R[c] >> 8) + 128; O[at + c] = v < 0 ? 0 : v > 255 ? 255 : v; }
        if (memcmp(O + at, K + at, 3)) { uint32_t p[2] = {x, y}; fwrite(p, 4, 2, d); fwrite(O + at, 1, 3, d); fwrite(K + at, 1, 3, d); nd++; }
    }
    fclose(d); d = fopen(av[4], "wb"); fwrite(O, 3, (size_t)W * H, d); fclose(d); printf("%d x %d comps %d bad tiles %d differing pixels %ld\n", W, H, q.comps, q.bad, nd);
}
