// census.c: the end test of the two raster coders, for the census (README.md). No third-party code: a port of
// probes/ptc-34720/coder.py (the defaults, one segment each for DC+LP and HP) and of probes/blc-34718/blc.c (the
// settled rule set), without the key. Hostile input: every length is checked, nothing allocated before a cap.
//   census 34720 [dump] < strip     one 34720 strip (PTC+MSHM header and all)
//   census 34718 < strip            one BLCR strip (header at byte 24, bands from 40)
//   census blc <hdr_off> < buf      a BLC image whose 16-byte header (96 00, token, 2 free bytes, height, width) is at hdr_off
// Output: lines "sum NAME N" (add up), "max NAME N" (take the largest), "fail ..." (one per failing stream or page, at most 20).
// With dump: one line "S band tile comp count m endbit status cksum" per nonempty 34720 substream (status ok/err/...).
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
typedef uint8_t u8; typedef int64_t i64;
static u8 *D; static long L;
/* ---- counters ---- */
#define MAXC 400
static struct { char n[64]; int mx; i64 v; } C[MAXC]; static int nc, nfail;
static i64 *slot(const char *n, int mx) { for (int i = 0; i < nc; i++) if (!strcmp(C[i].n, n)) return &C[i].v;
  if (nc == MAXC) { fprintf(stderr, "counter table full\n"); exit(2); } snprintf(C[nc].n, 64, "%s", n); C[nc].mx = mx; C[nc].v = mx ? -1 : 0; return &C[nc++].v; }
static void cnt(const char *n, i64 d) { *slot(n, 0) += d; }
static void mx(const char *n, i64 v) { i64 *p = slot(n, 1); if (v > *p) *p = v; }
static void flush(void) { for (int i = 0; i < nc; i++) printf("%s %s %lld\n", C[i].mx ? "max" : "sum", C[i].n, (long long)C[i].v); }
static u8 rd8(long o) { return o >= 0 && o < L ? D[o] : 0; }
static unsigned u16(long o) { return rd8(o) | rd8(o + 1) << 8; }
static unsigned u32(long o) { return u16(o) | (unsigned)u16(o + 2) << 16; }
/* ---- 34720 ---- */
typedef struct { const u8 *b; long N; long pos; } Bits;
static int bit(Bits *s) { long p = s->pos++; return p >= s->N ? 0 : (s->b[p >> 3] >> (7 - (p & 7))) & 1; }
static i64 readn(Bits *s, int k) { i64 v = 0; for (int i = 0; i < k; i++) v = v << 1 | bit(s); return v; }
typedef struct { i64 maxvk, maxmag, negz; int maxkr, maxk, maxkp, maxkrp; } St;
// segment: decode n symbols from pos; -> end position, or -1 (overrun: more than 64 bits past the end)
static long segment(const u8 *data, long len, long pos, long n, i64 *out, long base, St *st) {
  Bits s = { data, len * 8, pos }; long lim = s.N + 64; int kp = 8, krp = 4, k = 1, kr = 1; long o = 0;
  #define GR() do { vk = 0; while (bit(&s)) vk++; if (vk > st->maxvk) st->maxvk = vk; if (kr > st->maxkr) st->maxkr = kr; v = vk << kr | readn(&s, kr); } while (0)
  while (o < n) {
    if (s.pos > lim) return -1;
    i64 v, vk; int sg;
    if (k > st->maxk) st->maxk = k;
    if (k) {
      if (!bit(&s)) { long z = 1L << k; if (z > n - o) z = n - o; for (long i = 0; i < z; i++) out[base + o++] = 0; kp = kp + 10 > 160 ? 160 : kp + 10; k = kp >> 4; continue; }
      long z = readn(&s, k); if (z > n - o) z = n - o; for (long i = 0; i < z; i++) out[base + o++] = 0;
      if (o == n) break;
      sg = bit(&s); GR(); v += 1; kp = kp - 14 < 0 ? 0 : kp - 14;
    } else if (kr < 3) {
      if (!bit(&s)) { out[base + o++] = 0; kp = kp + 6 > 160 ? 160 : kp + 6; k = kp >> 4; continue; }
      sg = bit(&s); GR(); v += 1; kp = kp - 4 < 0 ? 0 : kp - 4;
    } else {
      sg = bit(&s); GR();
      if (sg && !v) st->negz++;
      kp = !v ? (kp + 4 > 160 ? 160 : kp + 4) : (kp - 4 < 0 ? 0 : kp - 4);
    }
    if (v > st->maxmag) st->maxmag = v;
    out[base + o++] = sg ? -v : v; k = kp >> 4;
    krp += (int)(vk > 1000 ? 1000 : vk) - 1; krp = krp < 0 ? 0 : krp > 80 ? 80 : krp; kr = krp >> 3;
    if (kp > st->maxkp) st->maxkp = kp; if (krp > st->maxkrp) st->maxkrp = krp;
  }
  return s.pos;
}
static i64 *VAL;
static uint64_t cksum(i64 *v, long n) { uint64_t h = 1469598103934665603ULL; for (long i = 0; i < n; i++) { uint64_t x = (uint64_t)v[i]; for (int j = 0; j < 8; j++) { h ^= (x >> (8 * j)) & 255; h *= 1099511628211ULL; } } return h; }
static void fail(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
#include <stdarg.h>
static void fail(const char *fmt, ...) { if (nfail++ >= 20) return; va_list a; va_start(a, fmt); printf("fail "); vprintf(fmt, a); printf("\n"); va_end(a); }
static int dump;
// one substream: status string, also counts
static const char *sub(const u8 *x, long len, int count, int m, int band, int tile, int comp, const char *tag) {
  St st = { 0 }; const char *why = "ok"; long e = 0; char nm[64];
  if (count > 256 * m) { cnt("count_over_256m", 1); why = "count>max"; }
  if (count > 65535) return "count>max";
  long seg1 = count < 16 * m ? count : 16 * m;
  e = segment(x, len, 0, seg1, VAL, 0, &st);
  if (e >= 0 && count > 16 * m) { e = segment(x, len, (e + 7) / 8 * 8, count - 16 * m, VAL, 16 * m, &st); }
  if (dump) printf("S %d %d %d %d %d %ld %s %016llx\n", band, tile, comp, count, m, e, e < 0 ? "err" : "ok", e < 0 ? 0ULL : (unsigned long long)cksum(VAL, count));
  if (e < 0) { cnt("stream_err_overrun", 1); return "err"; }
  if (st.maxvk > 0) mx("max_unary", st.maxvk);
  mx("max_magnitude", st.maxmag); mx("max_kr", st.maxkr); mx("max_k", st.maxk); mx("max_kp", st.maxkp); mx("max_krp", st.maxkrp); cnt("negative_zero", st.negz);
  if (st.maxvk > 4096) cnt("unary_over_4096", 1);
  if (!strcmp(why, "ok")) {
    long last = -1; i64 sum = 0; for (long i = 0; i < count; i++) { if (VAL[i]) last = i; sum += VAL[i]; }
    if (count > m) { if (last != count - 1) why = "last"; } else if (!sum) why = "dc0";
    if (!strcmp(why, "ok")) {
      long left = len * 8 - e;
      if (left < 0 || left >= 8) why = "len";
      else for (long i = e; i < len * 8; i++) if ((x[i >> 3] >> (7 - (i & 7))) & 1) { why = "tail"; break; }
    }
  }
  snprintf(nm, 64, "sub_%s_%s", tag, why); cnt(nm, 1);
  (void)comp;
  if (strcmp(why, "ok")) { fail("band %d tile %d comp %d count %d m %d end %ld of %ld bits: %s", band, tile, comp, count, m, e, len * 8, why); }
  return why;
}
static int run34720(void) {
  if (L < 86 || memcmp(D, "PTC+MSHM", 8)) { cnt("page_nomagic", 1); fail("no PTC+MSHM header"); return 1; }
  unsigned H = u32(60), W = u32(64), TW = u16(84), comps = u16(80);
  if (!(H > 0 && H <= 1 << 16 && W > 0 && W <= 1 << 16 && TW >= 16 && TW <= 4096 && TW % 16 == 0)) { cnt("page_geometry", 1); fail("geometry H %u W %u TW %u", H, W, TW); return 1; }
  VAL = malloc(sizeof(i64) * 65536); long nb = 2 * (long)((H + 31) / 32), offs[1 << 16]; long ok = 1;
  // the documented rule: exactly 2 ceil(H/32) bands, offsets (from the end of the table) nondecreasing, the last inside the data
  if (nb > 1 << 16 || 86 + 4 * nb > L) { cnt("band_table_short", 1); fail("band table of %ld does not fit", nb); free(VAL); cnt("page_fail", 1); return 1; }
  for (long b = 0; b < nb; b++) offs[b] = u32(86 + 4 * b);
  long base = 86 + 4 * nb; long nt_exp = (W + TW - 1) / TW;
  for (long b = 0; b < nb; b++) if (offs[b] > L - base || (b && offs[b] < offs[b - 1])) { cnt("band_offsets_bad", 1); fail("band offsets do not walk at band %ld", b); free(VAL); cnt("page_fail", 1); return 1; }
  cnt("bands", nb); { char b[64]; snprintf(b, 64, "bands_minus_2ceilH32_%+ld", nb - 2 * (long)((H + 31) / 32)); cnt(b, 1); }
  if (!nb || offs[0] != 0) { cnt("band0_offset_nonzero", 1); ok = 0; fail("first band offset %ld", nb ? offs[0] : -1); }
  for (long b = 0; b < nb; b++) {
    long s = base + offs[b], e = b + 1 < nb ? base + offs[b + 1] : L; if (s > L || e > L || e < s) { cnt("band_bounds", 1); fail("band %ld bounds", b); ok = 0; continue; }
    // tiles
    long ti = 0, p = s, ntl = 0; long tp[4096], tl[4096];
    while (p + 2 <= e && ntl < 4096) { long n = u16(p); if (n < 6 || p + n > e) { cnt("tile_bad", 1); fail("band %ld tile %ld bad length %ld", b, ntl, n); ok = 0; break; } tp[ntl] = p; tl[ntl++] = n; p += n; }
    if (p != e && ok) { cnt("band_tiles_leftover", 1); fail("band %ld: %ld bytes after its last tile", b, e - p); ok = 0; }
    if (ntl != nt_exp) { cnt("band_tiles_ne_ceilWTW", 1); fail("band %ld has %ld tiles, expected %ld", b, ntl, nt_exp); }
    cnt("tiles", ntl);
    for (ti = 0; ti < ntl; ti++) {
      long t0 = tp[ti], tn = tl[ti]; long q = t0 + 2; long sp[3], sl[3], sc[3]; int ns = 0, good = 1;
      while (q + 4 <= t0 + tn && ns < 3) { long n = u16(q); if (n < 4 || q + n > t0 + tn) { good = 0; break; } sp[ns] = q + 4; sl[ns] = n - 4; sc[ns] = u16(q + 2); ns++; q += n; }
      if (!good || q != t0 + tn) { cnt("tile_subs_bad", 1); fail("band %ld tile %ld substreams do not tile it", b, ti); ok = 0; continue; }
      { char nm[64]; snprintf(nm, 64, "tile_substreams_%d_comps_%u", ns, comps); cnt(nm, 1); }
      int edge = ti == ntl - 1; long w = (long)W - (long)TW * (ntl - 1);
      int m = TW / 16; if (edge && w > 0 && w < (long)TW) { int c = (w + 15) / 16; c += c & 1; if (c < m) m = c; }
      for (int ci = 0; ci < ns; ci++) {
        int mm = ci ? m / 2 : m; char tag[24]; snprintf(tag, 24, "%c_%s", "YUV"[ci], edge ? "edge" : "full");
        if (!sc[ci]) { if (sl[ci]) { cnt("sub_empty_with_data", 1); fail("band %ld tile %ld comp %d count 0 with %ld bytes", b, ti, ci, sl[ci]); ok = 0; } else cnt("sub_empty", 1); continue; }
        const char *r = sub(D + sp[ci], sl[ci], (int)sc[ci], mm, (int)b, (int)ti, ci, tag);
        if (strcmp(r, "ok")) ok = 0;
        if (sc[ci] > 0) mx(ci ? "max_count_chroma" : "max_count_luma", sc[ci]);
      }
    }
  }
  free(VAL); cnt(ok ? "page_ok" : "page_fail", 1); return !ok;
}
/* ---- BLC ---- */
static const int Up[6] = { 3, 3, 4, 5, 6, 8 }, Dn[7] = { 0, 3, 6, 6, 8, 10, 12 };
static long bpos;
static int bbit(void) { long p = bpos++; return p < L * 8 ? (D[p >> 3] >> (7 - (p & 7))) & 1 : 0; }
static u8 *im; static unsigned P;
static int fx(long y, long x) { if (y < 0 || x < 0 || x >= (long)P) return 0; return im[y * P + x]; }
static int cxt(long y, long x) { int c = 0; for (int t = -1; t <= 1; t++) c = c << 1 | fx(y - 2, x + t); for (int t = -2; t <= 2; t++) c = c << 1 | fx(y - 1, x + t); for (int t = -2; t <= -1; t++) c = c << 1 | fx(y, x + t); return c; }
// A BLC image: 16-byte header at hdr (96 00, token, 2 bytes, height, width LE u32), bands from hdr + 16 to the end of the buffer.
// Counts use the prefix pre. Returns 0 when it ends exactly on the last byte.
static int blcimg(long hdr, const char *pre) {
  unsigned H = u32(hdr + 8), W = u32(hdr + 12); char nm[96];
  #define BC(f) do { snprintf(nm, 96, "%s_" f, pre); cnt(nm, 1); } while (0)
  if (!(H > 0 && H <= 1 << 16 && W > 0 && W <= 1 << 16) || (unsigned long)(W + 7) / 8 * 8 * H > (1UL << 30)) { BC("geometry"); fail("%s geometry H %u W %u", pre, H, W); return 1; }
  P = (W + 7) / 8 * 8; im = calloc((size_t)P * H, 1); unsigned char *flg = calloc(H + 60, 1);
  int q[4096], kp[4096], runc[4096], st[4096];
  for (int i = 0; i < 4096; i++) { static const int T[] = { 7, 7, 6, 5, 5, 4, 3, 3, 2, 1, 0, 0, 0 }; q[i] = T[__builtin_popcount(i)]; kp[i] = 16; runc[i] = -1; st[i] = 0; }
  bpos = (hdr + 16) * 8; long nb = (H + 59) / 60; int padnz = 0; int result = 0;
  for (long b = 0; b < nb; b++) {
    long p0 = bpos; long y0 = b * 60, n = H - y0 < 60 ? H - y0 : 60; int m = bbit(); m = m << 1 | bbit(); int uni[60] = { 0 };
    if (bpos > L * 8 + 64) { BC("overrun"); fail("%s band %ld starts past the end", pre, b); result = 2; break; }
    if (m >= 2) {
      int w = bbit(); char mm[16]; snprintf(mm, 16, "mode%d%d", m == 3 ? 11 : 10, m == 3 ? 0 : w);
      if (m == 3) snprintf(mm, 16, "mode11"); else snprintf(mm, 16, w ? "mode10_1" : "mode10_0"); snprintf(nm, 96, "%s_band_%s", pre, mm); cnt(nm, 1);
      while (bpos & 7) { if (bbit()) padnz++; }
      for (long y = y0; y < y0 + n; y++) { flg[y] = !w; memset(im + y * P, !w, P); }
    } else {
      snprintf(nm, 96, "%s_band_mode%d%d", pre, m >> 1, m & 1); cnt(nm, 1);
      if (m == 1) { for (int r = 59; r >= 0; r--) uni[r] = bbit(); for (int r = 59; r >= 0; r--) flg[y0 + r] = !bbit(); }
      for (int i = 0; i < 4096; i++) runc[i] = -1;
      for (long r = 0; r < n; r++) {
        long y = y0 + r; u8 *p = im + y * P;
        if (uni[r]) { memset(p, flg[y], P); continue; }
        for (unsigned x = 0; x < W; x++) {
          int c = cxt(y, x), e = 0;
          if (runc[c] < 0) { int k = kp[c] / 16;
            if (!bbit()) { st[c] = 0; runc[c] = 1 << k; kp[c] += Up[k > 5 ? 5 : k]; if (kp[c] > 224) kp[c] = 224; }
            else { int rr = 0; for (int j = 0; j < k; j++) rr = rr << 1 | bbit(); st[c] = 1; runc[c] = rr; kp[c] -= Dn[k > 6 ? 6 : k]; if (kp[c] < 0) kp[c] = 0; } }
          if (st[c]) { if (runc[c] == 0) { e = 1; runc[c] = -1; } else runc[c]--; }
          else { if (--runc[c] == 0) runc[c] = -1; }
          int pr = q[c] >= 4 ? 0 : 1, val = pr ^ e; p[x] = val;
          if (val) { if (q[c] > 0) q[c]--; } else if (q[c] < 7) q[c]++;
        }
        for (unsigned x = W; x < P; x++) { int c = cxt(y, x); p[x] = p[W - 1]; if (p[x]) { if (q[c] > 0) q[c]--; } else if (q[c] < 7) q[c]++; }
        if (bpos > L * 8 + 64) break;
      }
      while (bpos & 7) { if (bbit()) padnz++; }
    }
    (void)p0;
    if (bpos > L * 8 + 64) { BC("overrun"); fail("%s band %ld ran past the end", pre, b); result = 2; break; }
  }
  free(im); free(flg);
  if (padnz) { snprintf(nm, 96, "%s_pad_bits_nonzero", pre); cnt(nm, padnz); }
  long endb = bpos / 8;
  if (!result) {
    if (endb == L && bpos % 8 == 0) { BC("end_exact"); }
    else { result = 1; if (endb < L) BC("end_early"); else BC("end_late"); fail("%s ends at byte %ld of %ld", pre, endb, L); }
  }
  return result;
}
static void hdrcheck(void) {
  // the constant part: bytes 0..23
  static const u8 K[24] = { 0x18, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0 };
  char nm[64];
  int diff = 0; for (int i = 0; i < 24; i++) if (i != 16 && i != 17 && D[i] != K[i]) diff++;
  if (diff) { cnt("blc_const_0_23_differs", 1); fail("bytes 0-23 differ from the constant in %d places (16-17 excluded)", diff); }
  snprintf(nm, 64, "blc_u16_at16_%04x", u16(16)); cnt(nm, 1);
  snprintf(nm, 64, "blc_u16_at24_%04x", u16(24)); cnt(nm, 1);
  snprintf(nm, 64, "blc_u16_at30_%04x", u16(30)); cnt(nm, 1);
}
static int run34718(void) {
  if (L < 40) { cnt("blc_short", 1); fail("strip shorter than 40"); return 1; }
  hdrcheck();
  if (!memcmp(D + 26, "BLCR", 4)) { cnt("blc_BLCR_pages", 1); int r = blcimg(24, "blcr"); cnt(r ? "blcr_page_fail" : "blcr_page_ok", 1); return r; }
  if (!memcmp(D + 26, "BLCT", 4)) { cnt("blc_BLCT_pages", 1); cnt("blct_pages_seen", 1); return 0; }   // the driver walks the sections
  cnt("blc_token_other", 1); fail("token %02x%02x%02x%02x", D[26], D[27], D[28], D[29]); return 1;
}
int main(int c, char **v) {
  if (c < 2) { fprintf(stderr, "usage: census 34720|34718|blc <hdr_off> < buf\n"); return 2; }
  long cap = 1L << 30; D = malloc(1 << 20); long n = 0, sz = 1 << 20; size_t r;
  while ((r = fread(D + n, 1, sz - n, stdin)) > 0) { n += r; if (n == sz) { if (sz >= cap) { fprintf(stderr, "input too large\n"); return 2; } sz *= 2; D = realloc(D, sz); } }
  L = n; int bad;
  if (!strcmp(v[1], "34720")) { dump = c > 2 && !strcmp(v[2], "dump"); bad = run34720(); }
  else if (!strcmp(v[1], "34718")) bad = run34718();
  else if (!strcmp(v[1], "blc") && c > 2) bad = blcimg(atol(v[2]), "blcimg");
  else { fprintf(stderr, "mode\n"); return 2; }
  if (!dump) flush();
  return bad ? 1 : 0;
}
