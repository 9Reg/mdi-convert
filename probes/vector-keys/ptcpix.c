/* Every record-123 payload of rec123.py's file, decoded to pixels with probes/ptc-34720/ptcfull.h (branch mdi-33/decode-spec; copy it beside or pass -I).
 * cc -O2 -g -fsanitize=address,undefined -fno-sanitize-recover -I DIR -o ptcpix ptcpix.c ; ptcpix PTC.bin [OUT.bin]
 * OUT.bin gets, per payload, u32 file, page, W, H and W x H x 3 bytes RGB, top row first (it holds page content: scratchpad only). Counts and ranges are printed.
 * The band count is 10's 2 ceil(H / 32), and the tile width the header's. */
#include "ptcfull.h"
static int decode_buf(const u8 *s, size_t l, Page *q) {
    memset(q, 0, sizeof *q);
    q->hdr = le(s + 48, 4); q->H = le(s + 60, 4); q->W = le(s + 64, 4); q->comps = le(s + 80, 2); q->c3 = le(s + 82, 2); q->TW = le(s + 84, 2);
    int nb = q->nb = 2 * ((q->H + 31) / 32); q->nt = (q->W + q->TW - 1) / q->TW; const u8 *base = s + 86 + 4 * nb;
    int nm = q->TW / 16, w = q->W - q->TW * (q->nt - 1), me = ((w + 15) / 16 + 1) / 2 * 2; if (me > nm) me = nm;
    for (int c = 0; c < 3; c++) { int m = nm * (q->nt - 1) + me; if (c) m /= 2; q->mw[c] = m; q->A[c] = calloc((size_t)nb * m * 16, 4); q->P[c] = calloc((size_t)nb * m * 256, 4); }
    for (int b = 0; b < nb; b++) {
        const u8 *p = base + le(s + 86 + 4 * b, 4), *e = b + 1 < nb ? base + le(s + 90 + 4 * b, 4) : s + l;
        for (int t = 0; t < q->nt; t++) {
            if (p + 2 > e) { q->bad++; break; }
            const u8 *te = p + le(p, 2), *x = p + 2; if (te < p + 2 || te > e) { q->bad++; break; }
            int ns = 0;
            for (int c = 0; c < 3 && x + 4 <= te; c++, ns++) {
                int len = le(x, 2), cnt = le(x + 2, 2), m = (t == q->nt - 1 ? me : nm) >> (c > 0), off = (nm >> (c > 0)) * t;
                if (len < 4 || x + len > te || cnt > (c ? 128 : 256) * m) { q->bad++; break; }
                static int32_t v[8192 + 2048]; memset(v, 0, sizeof v); Bits g = {x + 4, len - 4, 0}; x += len;
                if (!cnt) continue;
                segment(&g, cnt < 16 * m ? cnt : 16 * m, v); if (cnt > 16 * m) { g.p = (g.p + 7) / 8 * 8; segment(&g, cnt - 16 * m, v + 16 * m); }
                int32_t *A = q->A[c] + ((size_t)b * q->mw[c] + off) * 16, dc = 0;
                for (int k = 0; k < m; k++) { dc += v[k]; A[16 * k] = cnt <= m && k >= cnt ? 0 : dc; for (int j = 1; j < 16; j++) A[16 * k + SCAN[j - 1]] = v[m * j + k]; }
                if (cnt <= 16 * m) continue;
                static const int G0[4][6] = {{3, 1, 4, 5}, {4, 2, 6, 8, 9}, {5, 3, 7, 10, 12, 13}, {3, 11, 14, 15}}, G1[4][6] = {{3, 1, 4, 5}, {2, 2, 6}, {2, 3, 7}, {0}};
                const int (*G)[6] = c ? G1 : G0; int32_t *h = v + 16 * m; int wp = 16 * q->mw[c];
                for (int a = 0; a < 4; a++) for (int k = 0; k < 16 * m; k++) for (int z = 0; z < G[a][0]; z++, h++) {
                    int i = G[a][z + 1], bx = 4 * (4 * (k / 16) + HX[k % 16]), by = 4 * HY[k % 16];
                    q->P[c][(size_t)(16 * b + by + i / 4) * wp + 16 * off + bx + i % 4] = *h;
                }
            }
            q->bad += x != te || ns != q->comps; p = te;
        }
    }
    return 1;
}
int main(int ac, char **av) {
    FILE *f = fopen(av[1], "rb"), *of = ac > 2 ? fopen(av[2], "wb") : 0; uint32_t h[8]; long np = 0, bad = 0, px = 0, clip = 0, far = 0; I big = 0; int worst = 0; long one = 0, minmb[3] = {1 << 20, 1 << 20, 1 << 20}, minb = 1 << 20;
    /* energy of the spare rows and columns (what a wrong edge rule would disturb): mean |step| between neighbouring pixels at the four borders and inside, per size class */
    double E[3][5] = {{0}}; long N[3][5] = {{0}};
    while (fread(h, 4, 8, f) == 8) {
        uint32_t l = h[7]; u8 *s = malloc(l); if (fread(s, 1, l, f) != l) return 2; np++; Page q; decode_buf(s, l, &q); bad += q.bad > 0;
        int W = q.W, H = q.H, hp, wp[3]; int32_t *V[3];
        for (int c = 0; c < 3; c++) { I *p = plane(&q, c, &hp, &wp[c]); V[c] = malloc(4l * hp * wp[c]); for (long i = 0; i < (long)hp * wp[c]; i++) { V[c][i] = (p[i] + 1024) >> 11; if (llabs(p[i]) > big) big = llabs(p[i]); } free(p); if (q.mw[c] < minmb[c]) minmb[c] = q.mw[c]; }
        if (q.nb < minb) minb = q.nb;
        one += q.nt == 1; px += (long)W * H; u8 *o = malloc((size_t)W * H * 3); int n = W / 2; long cl = 0;
        for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) {
            long r = H - 1 - y; int j = x / 2, i = x & 1 ? j + 1 : j - 1; if (i < 0) i = 0; if (i > n - 1) i = n - 1; if (j > n - 1) j = n - 1;
            const int32_t *v1 = V[1] + r * wp[1], *v2 = V[2] + r * wp[2]; int a = (3 * v1[j] + v1[i] + 2) >> 2, g = (3 * v2[j] + v2[i] + 2) >> 2, Y = V[0][r * wp[0] + x], R[3] = {Y + a - g, Y + g, Y - a - g};
            for (int c = 0; c < 3; c++) { int v = (R[c] >> 8) + 128, u = v < 0 ? 0 : v > 255 ? 255 : v, d = abs(v - u); cl += d > 0; far += d > 24; if (d > worst) worst = d; o[3 * ((size_t)y * W + x) + c] = u; }
        }
        clip += cl; int k = W < 256 ? 0 : H < 32 ? 1 : 2;
#define G(y, x) o[3 * ((size_t)(y) * W + (x)) + 1]
        for (int y = 0; y < H; y++) { E[k][0] += abs(G(y, 0) - G(y, 1)); N[k][0]++; E[k][1] += abs(G(y, W - 1) - G(y, W - 2)); N[k][1]++; for (int x = 8; x + 9 < W; x++) { E[k][2] += abs(G(y, x) - G(y, x + 1)); N[k][2]++; } }
        for (int x = 0; x < W; x++) { E[k][3] += abs(G(0, x) - G(1, x)); N[k][3]++; E[k][4] += abs(G(H - 1, x) - G(H - 2, x)); N[k][4]++; }
        if (of) { uint32_t t[4] = {h[0], h[1], W, H}; fwrite(t, 4, 4, of); fwrite(o, 3, (size_t)W * H, of); }
        free(o); free(s); freepage(&q); for (int c = 0; c < 3; c++) free(V[c]);
    }
    printf("payloads %ld, with a layout fault %ld, pixels %ld, clipped samples %ld (over by more than 24: %ld, most %d), largest raw 2^%.1f, one tile %ld, fewest macroblocks across Y %ld Co %ld Cg %ld, fewest bands %ld\n", np, bad, px, clip, far, worst, log2(big + 1), one, minmb[0], minmb[1], minmb[2], minb);
    static const char *nm[3] = {"W < 256", "W >= 256, H < 32", "rest"};
    for (int k = 0; k < 3; k++) printf("%s: mean |step| of G at left %.2f right %.2f inside %.2f top %.2f bottom %.2f\n", nm[k], E[k][0] / N[k][0], E[k][1] / N[k][1], E[k][2] / N[k][2], E[k][3] / N[k][3], E[k][4] / N[k][4]);
}
