/* Edge track 1: whole pages decoded and scored against the converter's output, every pixel, edges included. The decoder's reference form.
 * cc -O3 -o ptcfull ptcfull.c ; ptcfull <media dir> <base>[:<page>,...] ...   (no pages: all that are 34720)
 * controls: VF pass order (1), ODD odd widths: 1 = chroma cut to floor(W / 2) columns and the last repeated (the rule), 0 = ceil, 2 = not cut;
 * UP: 2 = (3 a + b + 2) >> 2 (the rule), 0 1 3 other constants; LE: s[-1] = 0 repeat (the rule), 1 mirror s[1], 2 zero */
#include "ptcfull.h"
static int env(const char *n, int d) { return getenv(n) ? atoi(getenv(n)) : d; }
int main(int ac, char **av) {
    int oddm = env("ODD", 1), upr = env("UP", 2), lem = env("LE", 0); VF = env("VF", 1); long TP = 0, TW = 0, TG = 0; int np = 0, nz = 0;
    for (int a = 2; a < ac; a++) {
        char *col = strrchr(av[a], ':'), m[999], k[999], all[4096] = ""; if (col) *col = 0; sprintf(m, "%s/%s.mdi", av[1], av[a]); sprintf(k, "%s/mdi2tif/%s.tif", av[1], av[a]);
        if (!col) for (int i = 0; i < 400; i++) sprintf(all + strlen(all), "%d,", i);
        for (char *s = strtok(col ? col + 1 : all, ","); s; s = strtok(0, ",")) {
            int pg = atoi(s), W, H, spp; Page q; if (!decode(m, pg, &q)) continue;
            u8 *K = key(k, pg, &W, &H, &spp); if (!K || W != q.W || H != q.H) { printf("%s p%d no key (%d x %d spp %d, page %d x %d comps %d %d)\n", av[a], pg, W, H, spp, q.W, q.H, q.comps, q.c3); continue; }
            int32_t *V[3]; int hp, wp[3]; I big = 0;
            for (int c = 0; c < 3; c++) { I *p = plane(&q, c, &hp, &wp[c]); V[c] = malloc(4l * hp * wp[c]); for (long i = 0; i < (long)hp * wp[c]; i++) { V[c][i] = (p[i] + 1024) >> 11; if (llabs(p[i]) > big) big = llabs(p[i]); } free(p); }
            long wrong = 0, gt = 0, colr = 0; int mx = 0, n = oddm == 1 ? W / 2 : (W + 1) / 2, last = oddm == 2 ? n : n - 1;
            for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) {
                long r = H - 1 - y; int j = x / 2, i = x & 1 ? j + 1 : j - 1, z = i < 0 && lem == 2; if (i < 0) i = lem == 1; if (i > last) i = last; if (j > last) j = last;
                const int32_t *v1 = V[1] + r * wp[1], *v2 = V[2] + r * wp[2]; int o = (3 * v1[j] + (z ? 0 : v1[i]) + upr) >> 2, g = (3 * v2[j] + (z ? 0 : v2[i]) + upr) >> 2, Y = V[0][r * wp[0] + x];
                int R[3] = {Y + o - g, Y + g, Y - o - g}, e = 0; const u8 *kp = K + ((size_t)y * W + x) * spp; colr += spp == 3 && (kp[0] != kp[1] || kp[1] != kp[2]);
                for (int c = 0; c < 3; c++) { int v = (R[c] >> 8) + 128; v = v < 0 ? 0 : v > 255 ? 255 : v; int f = abs(v - kp[spp == 3 ? c : 0]); if (f > e) e = f; }
                wrong += e > 0; gt += e > 1; if (e > mx) mx = e;
            }
            printf("%s p%d %dx%d 0x%x px %ld coloured %ld wrong %ld >1 %ld max %d bands %d comps %d,%d bad tiles %d largest raw 2^%.1f\n", av[a], pg, W, H, q.hdr, (long)W * H, colr, wrong, gt, mx, q.nb, q.comps, q.c3, q.bad, log2(big + 1));
            np++; nz += wrong == 0; TP += (long)W * H; TW += wrong; TG += gt;
            fflush(stdout); freepage(&q); free(K); for (int c = 0; c < 3; c++) free(V[c]);
        }
    }
    printf("all: %d pages, %d of them with no wrong pixel; %ld px, %ld wrong, %ld off by more than 1\n", np, nz, TP, TW, TG);
}
