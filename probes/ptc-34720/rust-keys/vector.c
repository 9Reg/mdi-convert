/* drv <file>: the first 34720 page of a TIFF: width, height, components, FNV-1a-64 of the pixels (RGB, or
 * grey with one component), rows top first, as ptcfull.h decodes them. The loop is the one of the media driver. */
#include "../ptcfull.h"

static u8 lev(int v) { v = (v >> 8) + 128; return v < 0 ? 0 : v > 255 ? 255 : v; }
int main(int ac, char **av) {
    if (ac < 2) return 1;
    Page q;
    if (!decode(av[1], 0, &q)) { printf("decode-failed\n"); return 1; }
    int32_t *V[3] = {0}; int hp, wp[3];
    for (int c = 0; c < q.comps && c < 3; c++) {
        I *p = plane(&q, c, &hp, &wp[c]); V[c] = malloc(4l * hp * wp[c]);
        for (long j = 0; j < (long)hp * wp[c]; j++) V[c][j] = (p[j] + 1024) >> 11;
        free(p);
    }
    uint64_t h = 0xcbf29ce484222325ull; int last = q.W / 2 - 1;
    for (int y = 0; y < q.H; y++) for (int x = 0; x < q.W; x++) {
        long r = q.H - 1 - y; int Y = V[0][r * wp[0] + x]; u8 o[3]; int no = 1;
        if (q.comps == 3) {
            int j = x / 2, m = x & 1 ? j + 1 : j - 1; if (m < 0) m = 0; if (m > last) m = last; if (j > last) j = last;
            const int32_t *v1 = V[1] + r * wp[1], *v2 = V[2] + r * wp[2]; int co = (3 * v1[j] + v1[m] + 2) >> 2, cg = (3 * v2[j] + v2[m] + 2) >> 2;
            o[0] = lev(Y + co - cg); o[1] = lev(Y + cg); o[2] = lev(Y - co - cg); no = 3;
        } else o[0] = lev(Y);
        for (int c = 0; c < no; c++) { h ^= o[c]; h *= 0x100000001b3ull; }
    }
    printf("%d %d %d %016llx bad %d\n", q.W, q.H, q.comps, (unsigned long long)h, q.bad);
    return 0;
}
