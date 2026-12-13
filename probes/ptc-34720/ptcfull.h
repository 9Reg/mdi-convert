/* Edge track 1: a whole 34720 page from the MDI bytes, no model of the coder or layout left out, in plain C (ptcfull.c, eprobe.c include it).
 * The transform is exact integer arithmetic. Row 0 of a plane is the image's bottom row. */
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef int64_t I;
typedef uint8_t u8;
static u8 *slurp(const char *p, size_t *n) {
    FILE *f = fopen(p, "rb"); if (!f) return 0;
    fseek(f, 0, 2); *n = ftell(f); rewind(f); u8 *b = malloc(*n + 16); if (fread(b, 1, *n, f) != *n) exit(2); fclose(f); memset(b + *n, 0, 16); return b;
}
static uint32_t le(const u8 *b, int n) { uint32_t v = 0; for (int i = 0; i < n; i++) v |= (uint32_t)b[i] << 8 * i; return v; }
/* TIFF / MDI directory number pg; tag values */
typedef struct { const u8 *b; size_t n, o; int cnt; } Ifd;
static int ifd(const u8 *b, size_t n, int pg, Ifd *d) {
    size_t o = le(b + 4, 4);
    for (;; pg--) { if (!o || o + 2 > n) return 0; d->b = b; d->n = n; d->o = o; d->cnt = le(b + o, 2); if (!pg) return 1; o = le(b + o + 2 + 12 * d->cnt, 4); }
}
static uint32_t tag(const Ifd *d, int t, uint32_t i, uint32_t *c) {
    for (int k = 0; k < d->cnt; k++) {
        const u8 *e = d->b + d->o + 2 + 12 * k; if ((int)le(e, 2) != t) continue;
        int ty = le(e + 2, 2), sz = ty == 3 ? 2 : 4; uint32_t n = le(e + 4, 4); if (c) *c = n;
        const u8 *p = n * sz <= 4 ? e + 8 : d->b + le(e + 8, 4); return i < n ? le(p + sz * i, sz) : 0;
    }
    if (c) *c = 0;
    return 0;
}
/* the key: LZW (5) or uncompressed strips, 8-bit samples; spp returned */
static size_t lzw(const u8 *s, size_t n, u8 *o, size_t cap) {
    static uint16_t pre[4097]; static u8 ch[4097]; static int len[4097]; int nx = 258, w = 9, old = -1; size_t bp = 0, k = 0;
    for (int i = 0; i < 256; i++) { ch[i] = i; len[i] = 1; }
    while (bp + w <= 8 * n) {
        uint32_t v = (s[bp >> 3] << 16 | s[(bp >> 3) + 1] << 8 | s[(bp >> 3) + 2]) >> (24 - w - (bp & 7)) & ((1 << w) - 1); bp += w;
        if (v == 257) break;
        if (v == 256) { nx = 258; w = 9; old = -1; continue; }
        int c = (int)v < nx ? (int)v : old; int L = len[c]; size_t e = k + L; int q = c;
        if (e + 1 > cap) return k;
        for (int i = L; i--;) { o[k + i] = ch[q]; q = pre[q]; }
        if ((int)v >= nx && old >= 0) { o[e] = o[k]; e++; }
        if (old >= 0 && nx < 4096) { pre[nx] = old; ch[nx] = o[k]; len[nx] = len[old] + 1; nx++; }
        k = e; old = v; w = nx >= 4095 ? 12 : nx >= 2047 ? 12 : nx >= 1023 ? 11 : nx >= 511 ? 10 : 9;
    }
    return k;
}
static u8 *key(const char *p, int pg, int *W, int *H, int *spp) {
    size_t n; u8 *b = slurp(p, &n); Ifd d; uint32_t c;
    if (!b || !ifd(b, n, pg, &d)) return 0;
    *W = tag(&d, 256, 0, 0); *H = tag(&d, 257, 0, 0); *spp = tag(&d, 277, 0, 0); int comp = tag(&d, 259, 0, 0), rps = tag(&d, 278, 0, 0);
    if (!*spp) *spp = 1;
    if (tag(&d, 258, 0, 0) != 8 || (comp != 5 && comp != 1) || tag(&d, 317, 0, 0) > 1) { free(b); return 0; }
    size_t rb = (size_t)*W * *spp; u8 *o = malloc(rb * *H + 8192); tag(&d, 273, 0, &c); if (!rps) rps = *H;
    for (uint32_t i = 0; i < c; i++) {
        size_t y = (size_t)i * rps; if (y >= (size_t)*H) break; size_t cap = rb * ((size_t)*H - y < (size_t)rps ? *H - y : rps);
        const u8 *s = b + tag(&d, 273, i, 0); size_t l = tag(&d, 279, i, 0);
        if (comp == 5) lzw(s, l, o + rb * y, cap + 1); else memcpy(o + rb * y, s, cap < l ? cap : l);
    }
    free(b); return o;
}
/* entropy coder (ptcdec.py) */
typedef struct { const u8 *b; size_t n, p; } Bits;
static int bit(Bits *s) { size_t p = s->p++; return p < 8 * s->n ? s->b[p >> 3] >> (7 - (p & 7)) & 1 : 0; }
static int rd(Bits *s, int w) { int v = 0; while (w--) v = v << 1 | bit(s); return v; }
static void segment(Bits *s, int n, int32_t *o) {
    int kp = 8, krp = 4, k = 1, kr = 1, i = 0;
    while (i < n) {
        int sg, vk = 0, v, add;
        if (k) {
            if (!bit(s)) { i += 1 << k; kp = kp + 10 > 160 ? 160 : kp + 10; k = kp >> 4; continue; }
            i += rd(s, k); if (i >= n) break; sg = bit(s); add = 1; kp = kp < 14 ? 0 : kp - 14;
        } else if (kr < 3) {
            if (!bit(s)) { i++; kp += 6; k = kp >> 4; continue; }
            sg = bit(s); add = 1; kp = kp < 4 ? 0 : kp - 4;
        } else { sg = bit(s); add = 0; }
        while (bit(s)) if (++vk > 4096) return;
        v = (vk << kr | rd(s, kr)) + add;
        if (!add) kp = v ? (kp < 4 ? 0 : kp - 4) : kp + 4;
        o[i++] = sg ? -v : v; k = kp >> 4; krp += vk - 1; krp = krp < 0 ? 0 : krp > 80 ? 80 : krp; kr = krp >> 3;
    }
}
typedef struct { int H, W, TW, nb, nt, comps, c3, mw[3]; uint32_t hdr; int32_t *A[3], *P[3]; int bad; } Page;
static const int SCAN[15] = {1, 4, 5, 2, 6, 8, 9, 3, 7, 10, 12, 13, 11, 14, 15}, HX[16] = {0, 1, 1, 0, 0, 0, 1, 1, 2, 2, 3, 3, 3, 2, 2, 3}, HY[16] = {0, 0, 1, 1, 2, 3, 3, 2, 2, 3, 3, 2, 1, 1, 0, 0};
static int decode(const char *path, int pg, Page *q) {
    size_t n; u8 *f = slurp(path, &n); Ifd d; memset(q, 0, sizeof *q);
    if (!f || !ifd(f, n, pg, &d) || tag(&d, 259, 0, 0) != 34720) { free(f); return 0; }
    const u8 *s = f + tag(&d, 273, 0, 0); size_t l = tag(&d, 279, 0, 0);
    q->hdr = le(s + 48, 4); q->H = le(s + 60, 4); q->W = le(s + 64, 4); q->comps = le(s + 80, 2); q->c3 = le(s + 82, 2); q->TW = le(s + 84, 2);
    int nb = 2 * ((q->H + 31) / 32); if (86 + 4 * (size_t)nb > l) { q->bad++; free(f); return 0; }
    q->nb = nb; q->nt = (q->W + q->TW - 1) / q->TW; const u8 *base = s + 86 + 4 * nb;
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
                if (len < 4 || x + len > te || cnt > 256 * m) { q->bad++; break; }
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
    free(f); return 1;
}
static void freepage(Page *q) { for (int c = 0; c < 3; c++) { free(q->A[c]); free(q->P[c]); } }
/* The transform, exact, in integers. One pass over nblk blocks along stride st (element (c0 c1 c2 c3) of a block = p[0 .. 3 st]), rep times at stride rs.
 * half(x) = (x + 1) >> 1. The same pass on both axes and both levels; its output is 4 x the orthogonal size, so a level (two passes) is 16 x. */
#define half(x) (((x) + 1) >> 1)
static void pass(const I *in, I *out, int nblk, ptrdiff_t st, int rep, ptrdiff_t rs) {
    for (int k = 0; k + 1 < nblk; k++) for (int r = 0; r < rep; r++) {
        const I *L = in + 4 * k * st + r * rs, *Q = L + 4 * st; I *d = out + (4 * k + 2) * st + r * rs;
        I U = Q[0] + Q[st] + half(Q[3 * st]), V = L[0] - L[st] - half(L[3 * st]), C = Q[2 * st] + Q[3 * st] - half(Q[st]), S = L[2 * st] - L[3 * st] + half(L[st]);
        I s = U + V, X1 = U - V, X2 = C + S, X3 = C - S, X0 = 2 * s + half(s), a = X0 + 2 * X2, b = X0 - 2 * X2, c = 2 * X1 + X3, e = X1 - 2 * X3;
        d[0] = a - c; d[st] = b - e; d[2 * st] = b + e; d[3 * st] = a + c;
    }
    for (int r = 0; r < rep; r++) for (int z = 0; z < 2; z++) {     /* the first and the last block of the plane */
        ptrdiff_t of = r * rs + (z ? (4 * (ptrdiff_t)nblk - 4) * st : 0); const I *p = in + of; I *q = out + of + (z ? 2 * st : 0), o1 = p[st] + half(p[3 * st]), o3 = p[3 * st] - half(p[st]);
        I U = 5 * (z ? p[0] - o1 : p[0] + o1), C = 4 * (z ? p[2 * st] - o3 : p[2 * st] + o3); q[0] = U + C; q[st] = U - C;
    }
}
static int VF = 1;      /* pass order (bit 1 level 2, bit 0 level 1; 1 = vertical first): level 2 along the rows first, level 1 along the columns first */
static void level(I *D, I *tmp, int h, int w, int vf) {
    if (vf) { pass(D, tmp, h / 4, w, w, 1); pass(tmp, D, w / 4, 1, h, w); }
    else { pass(D, tmp, w / 4, 1, h, w); pass(tmp, D, h / 4, w, w, 1); }
}
/* component c in 2^-19 pixel around 0; level 2's samples (16 x) are rounded to nearest before level 1 */
static I *plane(const Page *q, int c, int *Hp, int *Wp) {
    int nb = q->nb, m = q->mw[c], h4 = 4 * nb, w4 = 4 * m, h = 16 * nb, w = 16 * m; I qs = ((I)q->hdr * 16 + 50) / 100, hs = q->hdr; *Hp = h; *Wp = w;
    I *D = malloc(sizeof(I) * h4 * w4), *t = malloc(sizeof(I) * h * w), *P = malloc(sizeof(I) * h * w);
    for (int b = 0; b < nb; b++) for (int k = 0; k < m; k++) for (int i = 0; i < 16; i++) D[(size_t)(4 * b + i / 4) * w4 + 4 * k + i % 4] = q->A[c][((size_t)b * m + k) * 16 + i] * qs;
    level(D, t, h4, w4, VF & 2);
    for (size_t i = 0; i < (size_t)h * w; i++) P[i] = q->P[c][i] * hs;
    for (int y = 0; y < h4; y++) for (int x = 0; x < w4; x++) P[(size_t)4 * y * w + 4 * x] = (D[(size_t)y * w4 + x] + 8) >> 4;
    level(P, t, h, w, VF & 1); free(D); free(t); return P;
}
