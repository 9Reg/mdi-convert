/* Record 123, part 2: every payload against MDI-FORMAT section 10, "A decoder refuses", every rule, run on rec123.py's file.
 * cc -O2 -o ptcend ptcend.c ; ptcend PTC.bin        prints counts of header values and of faults. The coder is probes/ptc-34720/ptcfull.h's. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef uint8_t u8;
static uint32_t le(const u8 *b, int n) { uint32_t v = 0; for (int i = 0; i < n; i++) v |= (uint32_t)b[i] << 8 * i; return v; }
#define MAXF 64
static char nm[MAXF][80]; static long ct[MAXF]; static int nn;
static void cnt(const char *s) { for (int i = 0; i < nn; i++) if (!strcmp(nm[i], s)) { ct[i]++; return; } if (nn < MAXF) { snprintf(nm[nn], 80, "%s", s); ct[nn++] = 1; } }
typedef struct { const u8 *b; size_t n, p; int over; } Bits;
static int bit(Bits *s) { size_t p = s->p++; if (p >= 8 * s->n) { s->over = 1; return 0; } return s->b[p >> 3] >> (7 - (p & 7)) & 1; }
static int rd(Bits *s, int w) { int v = 0; while (w--) v = v << 1 | bit(s); return v; }
static int maxu, negz, runend; static long maxv;
static void segment(Bits *s, int n, int32_t *o) {
    int kp = 8, krp = 4, k = 1, kr = 1, i = 0;
    while (i < n && !s->over) {
        int sg, vk = 0, v, add;
        if (k) {
            if (!bit(s)) { i += 1 << k; kp = kp + 10 > 160 ? 160 : kp + 10; k = kp >> 4; continue; }
            i += rd(s, k); if (i >= n) { runend++; break; } sg = bit(s); add = 1; kp = kp < 14 ? 0 : kp - 14;
        } else if (kr < 3) {
            if (!bit(s)) { i++; kp += 6; k = kp >> 4; continue; }
            sg = bit(s); add = 1; kp = kp < 4 ? 0 : kp - 4;
        } else { sg = bit(s); add = 0; }
        while (bit(s)) if (++vk > 4096) { s->over = 1; return; }
        if (vk > maxu) maxu = vk;
        v = (vk << kr | rd(s, kr)) + add; if (v > maxv) maxv = v; if (!v && sg) negz++;
        if (!add) kp = v ? (kp < 4 ? 0 : kp - 4) : kp + 4;
        o[i++] = sg ? -v : v; k = kp >> 4; krp += vk - 1; krp = krp < 0 ? 0 : krp > 80 ? 80 : krp; kr = krp >> 3;
    }
}
int main(int ac, char **av) {
    FILE *f = fopen(av[1], "rb"); uint32_t h[8]; long np = 0, ok = 0, ns = 0, nsc = 0, nt_ = 0; (void)ac;
    while (fread(h, 4, 8, f) == 8) {
        uint32_t l = h[7]; u8 *s = malloc(l + 16); if (fread(s, 1, l, f) != l) return 2; memset(s + l, 0, 16); np++; int bad = 0; char m[80];
#define BAD(x) do { bad++; cnt("FAULT " x); } while (0)
        uint32_t q = le(s + 48, 4), H = le(s + 60, 4), W = le(s + 64, 4), comps = le(s + 80, 2), TW = le(s + 84, 2);
        static const int z[] = {12, 16, 28, 32, 36, 56}; for (int i = 0; i < 6; i++) if (le(s + z[i], 4)) BAD("header zero bytes");
        if (le(s + 8, 4) != 20 || le(s + 24, 4) != 1 || le(s + 44, 2) != 2 || le(s + 46, 2) != 1) BAD("header constants");
        if (le(s + 20, 4) != l - 86 || le(s + 40, 4) != l - 86) BAD("header lengths");
        if (q != le(s + 52, 4)) BAD("48 != 52");
        snprintf(m, 80, "quantiser 0x%x", q); cnt(m); snprintf(m, 80, "resolution %u,%u bits %u comps %u,%u", le(s + 68, 4), le(s + 72, 4), le(s + 76, 4), comps, le(s + 82, 2)); cnt(m);
        uint32_t r = (W + 31) / 32 * 32; if (r > 256) r = 256; if (TW != r) BAD("tile width"); snprintf(m, 80, "tile width %u%s", TW, W <= 32 ? " (W <= 32)" : ""); cnt(m);
        int nt = (W + TW - 1) / TW, nm_ = TW / 16, w = W - TW * (nt - 1), me = ((w + 15) / 16 + 1) / 2 * 2; if (me > nm_) me = nm_;
        uint32_t nb = 2 * ((H + 31) / 32); const u8 *base = s + 86 + 4 * nb; uint32_t body = l - 86 - 4 * nb;
        if (l < 86 + 4 * nb || le(s + 86, 4)) { BAD("band table"); free(s); continue; }
        snprintf(m, 80, "bands - ceil(H / 16): %u", nb - (H + 15) / 16); cnt(m); if (W & 1) cnt("odd W"); if (H & 1) cnt("odd H"); if (W < 16) cnt("W < 16"); if (H < 16) cnt("H < 16"); if (W < 2) cnt("W = 1"); if (nb == 2) cnt("2 bands only"); if (nt == 1) cnt("one tile across");
        for (uint32_t b = 0; b < nb; b++) {
            uint32_t o = le(s + 86 + 4 * b, 4), e = b + 1 < nb ? le(s + 90 + 4 * b, 4) : body; if (o > e || e > body) { BAD("band offsets"); break; }
            const u8 *p = base + o, *ee = base + e;
            for (int t = 0; t < nt; t++) {
                if (p + 2 > ee) { BAD("tile out of band"); break; }
                const u8 *te = p + le(p, 2), *x = p + 2; if (te < p + 2 + 4 * comps || te > ee) { BAD("tile length"); break; } nt_++;
                for (uint32_t c = 0; c < comps; c++) {
                    if (x + 4 > te) { BAD("substream missing"); break; }
                    int len = le(x, 2), n = le(x + 2, 2), M = (t == nt - 1 ? me : nm_) >> (c > 0); if (len < 4 || x + len > te) { BAD("substream length"); break; }
                    if (n > (c ? 128 : 256) * M) BAD("count");
                    static int32_t v[4096 + 70000]; memset(v, 0, sizeof v); Bits g = {x + 4, len - 4, 0, 0}; x += len; ns++; if (!n) { if (len != 4) BAD("count 0 with bits"); continue; } nsc++;
                    segment(&g, n < 16 * M ? n : 16 * M, v);
                    if (n > 16 * M) { while (g.p & 7) if (bit(&g)) BAD("seam bit"); segment(&g, n - 16 * M, v + 16 * M); }
                    if (g.over) BAD("read past end"); else { if (8 * g.n - g.p >= 8) BAD("8 or more bits left"); while (g.p < 8 * g.n) if (bit(&g)) { BAD("left-over bit set"); break; } }
                    if (n <= M) { int d = 0; for (int i = 0; i < n; i++) d += v[i]; if (!d) BAD("last DC sum 0"); } else if (!v[n - 1]) BAD("last symbol 0");
                }
                if (x != te) BAD("bytes left in tile"); p = te;
            }
            if (p != ee) BAD("bytes left in band");
        }
        ok += !bad; free(s);
    }
    printf("payloads %ld, no fault %ld, tiles %ld, substreams %ld (%ld nonempty), largest unary %d, largest magnitude %ld, negative zeros %d, 1-runs to the end %d\n", np, ok, nt_, ns, nsc, maxu, maxv, negz, runend);
    for (int i = 0; i < nn; i++) printf("%ld %s\n", ct[i], nm[i]);
}
