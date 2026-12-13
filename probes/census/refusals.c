// refusals.c: census.c plus what the specs refuse (README.md, "Refusals against the share"), plus a G4 (ITU-T T.6) decoder.
// census.c: the end test of the two raster coders, for the census (README.md). No third-party code: a port of
// probes/ptc-34720/coder.py (the defaults, one segment each for DC+LP and HP) and of probes/blc-34718/blc.c (the
// settled rule set), without the key. Hostile input: every length is checked, nothing allocated before a cap.
//   census 34720 [dump] < strip     one 34720 strip (PTC+MSHM header and all)
//   census 34718 < strip            one BLCR strip (header at byte 24, bands from 40)
//   census blc <hdr_off> < buf      a BLC image whose 16-byte header (96 00, token, 2 free bytes, height, width) is at hdr_off
//   refusals g4 W H [key polarity] < strip            one code 4 strip, with a packed key page if named
//   refusals g4img W H out < strip                    the same, and the decoded page to a file (one byte a pixel, 1 = black)
//   refusals g4fault W H out row n < strip            the same with one V0 code (the n-th of the row) misread as VR1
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
typedef struct { i64 maxvk, maxmag, negz, rc[2][4]; int maxkr, maxk, maxkp, maxkrp, seg; } St;   // rc[seg]: 1-run exact, 1-run past, 0-run exact, 0-run past (the segment's end)
// segment: decode n symbols from pos; -> end position, or -1 (overrun: more than 64 bits past the end)
static long segment(const u8 *data, long len, long pos, long n, i64 *out, long base, St *st) {
  Bits s = { data, len * 8, pos }; long lim = s.N + 64; int kp = 8, krp = 4, k = 1, kr = 1; long o = 0;
  #define GR() do { vk = 0; while (bit(&s)) vk++; if (vk > st->maxvk) st->maxvk = vk; if (kr > st->maxkr) st->maxkr = kr; v = vk << kr | readn(&s, kr); } while (0)
  while (o < n) {
    if (s.pos > lim) return -1;
    i64 v, vk; int sg;
    if (k > st->maxk) st->maxk = k;
    if (k) {
      if (!bit(&s)) { long z = 1L << k; if (z == n - o) st->rc[st->seg][2]++; if (z > n - o) { st->rc[st->seg][3]++; z = n - o; } for (long i = 0; i < z; i++) out[base + o++] = 0; kp = kp + 10 > 160 ? 160 : kp + 10; k = kp >> 4; continue; }
      long z = readn(&s, k); if (z == n - o) st->rc[st->seg][0]++; if (z > n - o) { st->rc[st->seg][1]++; z = n - o; } for (long i = 0; i < z; i++) out[base + o++] = 0;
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
  { long full = (comp ? 128L : 256L) * m; char b[64];                       // the spec's full count: 256 M luma, 128 M chroma, M the substream's own macroblocks
    snprintf(b, 64, "count_over_full_%s", comp ? "chroma" : "luma"); if (count > full) cnt(b, 1);
    if (comp && count > 256L * m) cnt("count_over_256m_chroma", 1);          // what census.c tested
    if (!comp && count > 256L * m) cnt("count_over_256m_luma", 1);
    snprintf(b, 64, "count_x1000_per_full_%s", comp ? "chroma" : "luma"); mx(b, (i64)count * 1000 / full);
    if (comp ? count > 1024 : count > 4096) cnt("count_over_0001_cap", 1);
    mx("max_sub_len", len); }
  if (count > 256 * m) { cnt("count_over_256m", 1); why = "count>max"; }
  if (count > 65535) return "count>max";
  long seg1 = count < 16 * m ? count : 16 * m;
  st.seg = 0; e = segment(x, len, 0, seg1, VAL, 0, &st);
  if (e >= 0 && count > 16 * m) {
    cnt("segments_hp", 1);
    for (long i = e; i < (e + 7) / 8 * 8; i++) if ((x[i >> 3] >> (7 - (i & 7))) & 1) { cnt("seam_pad_bits_nonzero", 1); break; }
    st.seg = 1; e = segment(x, len, (e + 7) / 8 * 8, count - 16 * m, VAL, 16 * m, &st); }
  for (int sg = 0; sg < 2; sg++) { static const char *N[4] = { "run1_exact_end", "run1_past_end", "run0_exact_end", "run0_past_end" };
    for (int j = 0; j < 4; j++) if (st.rc[sg][j]) { char b[64]; snprintf(b, 64, "%s_seg%d_%s", N[j], sg, comp ? "chroma" : "luma"); cnt(b, st.rc[sg][j]);
      if (j < 2) { snprintf(b, 64, "substreams_with_%s", N[j]); cnt(b, 1); } } }
  if (dump) printf("S %d %d %d %d %d %ld %s %016llx\n", band, tile, comp, count, m, e, e < 0 ? "err" : "ok", e < 0 ? 0ULL : (unsigned long long)cksum(VAL, count));
  if (e < 0) { cnt("stream_err_overrun", 1); return "err"; }
  if (st.maxvk > 0) mx("max_unary", st.maxvk);
  mx("max_magnitude", st.maxmag); mx("max_kr", st.maxkr); mx("max_k", st.maxk); mx("max_kp", st.maxkp); mx("max_krp", st.maxkrp); cnt("negative_zero", st.negz);
  if (st.maxvk > 4096) cnt("unary_over_4096", 1); if (st.maxvk > 4095) cnt("unary_over_4095", 1); if (st.maxmag > (1 << 22)) cnt("magnitude_over_2e22", 1);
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
  mx("page_W", W); mx("page_H", H); mx("page_pixels", (i64)W * H); mx("tile_width", TW);
  if (W < 64) cnt("page_W_under_64", 1); if (H < 64) cnt("page_H_under_64", 1); if (W < 16) cnt("page_W_under_16", 1); if (H < 16) cnt("page_H_under_16", 1);
  if (W == 1) cnt("page_W_is_1", 1);
  { long want = (long)(W + 63) / 64 * 64; if (want > 256) want = 256; cnt(TW == want ? "tile_width_rule_ok" : "tile_width_rule_broken", 1); if (TW != want && TW == (long)(W + 63) / 64 * 64) cnt("tile_width_is_W_up_to_64_only", 1); }
  VAL = malloc(sizeof(i64) * 65536); long nb = 2 * (long)((H + 31) / 32), offs[1 << 16]; long ok = 1;
  // the documented rule: exactly 2 ceil(H/32) bands, offsets (from the end of the table) nondecreasing, the last inside the data
  if (nb > 1 << 16 || 86 + 4 * nb > L) { cnt("band_table_short", 1); fail("band table of %ld does not fit", nb); free(VAL); cnt("page_fail", 1); return 1; }
  for (long b = 0; b < nb; b++) offs[b] = u32(86 + 4 * b);
  long base = 86 + 4 * nb; long ntiles_all = 0; long nt_exp = (W + TW - 1) / TW;
  for (long b = 0; b < nb; b++) if (offs[b] > L - base || (b && offs[b] < offs[b - 1])) { cnt("band_offsets_bad", 1); fail("band offsets do not walk at band %ld", b); free(VAL); cnt("page_fail", 1); return 1; }
  cnt("bands", nb); mx("max_bands", nb); { char b[64]; snprintf(b, 64, "bands_minus_2ceilH32_%+ld", nb - 2 * (long)((H + 31) / 32)); cnt(b, 1); }
  if (!nb || offs[0] != 0) { cnt("band0_offset_nonzero", 1); ok = 0; fail("first band offset %ld", nb ? offs[0] : -1); }
  for (long b = 0; b < nb; b++) {
    long s = base + offs[b], e = b + 1 < nb ? base + offs[b + 1] : L; if (s > L || e > L || e < s) { cnt("band_bounds", 1); fail("band %ld bounds", b); ok = 0; continue; }
    // tiles
    long ti = 0, p = s, ntl = 0; long tp[4096], tl[4096];
    while (p + 2 <= e && ntl < 4096) { long n = u16(p); if (n >= 6) mx("max_tile_len", n); if (n < 6 || p + n > e) { cnt("tile_bad", 1); fail("band %ld tile %ld bad length %ld", b, ntl, n); ok = 0; break; } tp[ntl] = p; tl[ntl++] = n; p += n; }
    if (p != e && ok) { cnt("band_tiles_leftover", 1); fail("band %ld: %ld bytes after its last tile", b, e - p); ok = 0; }
    if (ntl != nt_exp) { cnt("band_tiles_ne_ceilWTW", 1); fail("band %ld has %ld tiles, expected %ld", b, ntl, nt_exp); }
    cnt("tiles", ntl); mx("max_tiles_per_band", ntl); ntiles_all += ntl;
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
  { long need = 86 + 4 * nb + (long)(2 + 4 * (comps == 1 ? 1 : 3)) * ntiles_all; cnt(need > L ? "layout_minimum_over_strip" : "layout_minimum_within_strip", 1); }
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
  snprintf(nm, 96, "%s_W", pre); mx(nm, W); snprintf(nm, 96, "%s_H", pre); mx(nm, H); snprintf(nm, 96, "%s_pixels", pre); mx(nm, (i64)W * H);
  if (W < 64 || H < 64) { snprintf(nm, 96, "%s_under_64_a_side", pre); cnt(nm, 1); }
  P = (W + 7) / 8 * 8; im = calloc((size_t)P * H, 1); unsigned char *flg = calloc(H + 60, 1);
  int q[4096], kp[4096], runc[4096], st[4096];
  for (int i = 0; i < 4096; i++) { static const int T[] = { 7, 7, 6, 5, 5, 4, 3, 3, 2, 1, 0, 0, 0 }; q[i] = T[__builtin_popcount(i)]; kp[i] = 16; runc[i] = -1; st[i] = 0; }
  bpos = (hdr + 16) * 8; long nb = (H + 59) / 60; int padnz = 0, padnz10 = 0, padnzc = 0; long spare_nz = 0, spare_flag_bits = 0; int result = 0;
  for (long b = 0; b < nb; b++) {
    long p0 = bpos; long y0 = b * 60, n = H - y0 < 60 ? H - y0 : 60; int m = bbit(); m = m << 1 | bbit(); int uni[60] = { 0 };
    if (bpos > L * 8 + 64) { BC("overrun"); fail("%s band %ld starts past the end", pre, b); result = 2; break; }
    if (m >= 2) {
      int w = bbit(); char mm[16]; snprintf(mm, 16, "mode%d%d", m == 3 ? 11 : 10, m == 3 ? 0 : w);
      if (m == 3) snprintf(mm, 16, "mode11"); else snprintf(mm, 16, w ? "mode10_1" : "mode10_0"); snprintf(nm, 96, "%s_band_%s", pre, mm); cnt(nm, 1);
      while (bpos & 7) { if (bbit()) { padnz++; padnz10++; } }
      for (long y = y0; y < y0 + n; y++) { flg[y] = !w; memset(im + y * P, !w, P); }
    } else {
      snprintf(nm, 96, "%s_band_mode%d%d", pre, m >> 1, m & 1); cnt(nm, 1);
      if (m == 1) { for (int r = 59; r >= 0; r--) { uni[r] = bbit(); if (r >= n) { spare_flag_bits++; if (uni[r]) spare_nz++; } } for (int r = 59; r >= 0; r--) { int f = bbit(); flg[y0 + r] = !f; if (r >= n) { spare_flag_bits++; if (f) spare_nz++; } } }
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
      while (bpos & 7) { if (bbit()) { padnz++; padnzc++; } }
    }
    (void)p0;
    if (bpos > L * 8 + 64) { BC("overrun"); fail("%s band %ld ran past the end", pre, b); result = 2; break; }
  }
  { long b1 = 0, b0 = 0; for (unsigned x = 0; x < W; x++) { if (im[(long)(H - 1) * P + x]) b1++; else b0++; }
    snprintf(nm, 96, "%s_lastrow_ones", pre); mx(nm, b1); snprintf(nm, 96, "%s_lastrow_zeros", pre); mx(nm, b0); }
  free(im); free(flg);
  { snprintf(nm, 96, "%s_pad_nz_after_mode10_band", pre); cnt(nm, padnz10); snprintf(nm, 96, "%s_pad_nz_after_coded_band", pre); cnt(nm, padnzc);
    snprintf(nm, 96, "%s_spare_flag_bits_examined", pre); cnt(nm, spare_flag_bits); snprintf(nm, 96, "%s_spare_flag_bits_nonzero", pre); cnt(nm, spare_nz); }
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
/* ---- G4: ITU-T T.6 (S62), written from the Recommendation's tables; nothing from any other decoder ---- */
// Run-length code words, as bit strings, from T.6 Tables 2 and 3 (the same as T.4's): terminating 0..63, make-up 64..1728, extended make-up 1792..2560.
static const char *WT[64] = { "00110101","000111","0111","1000","1011","1100","1110","1111","10011","10100","00111","01000","001000","000011","110100","110101",
  "101010","101011","0100111","0001100","0001000","0010111","0000011","0000100","0101000","0101011","0010011","0100100","0011000","00000010","00000011","00011010",
  "00011011","00010010","00010011","00010100","00010101","00010110","00010111","00101000","00101001","00101010","00101011","00101100","00101101","00000100","00000101","00001010",
  "00001011","01010010","01010011","01010100","01010101","00100100","00100101","01011000","01011001","01011010","01011011","01001010","01001011","00110010","00110011","00110100" };
static const char *BT[64] = { "0000110111","010","11","10","011","0011","0010","00011","000101","000100","0000100","0000101","0000111","00000100","00000111","000011000",
  "0000010111","0000011000","0000001000","00001100111","00001101000","00001101100","00000110111","00000101000","00000010111","00000011000","000011001010","000011001011","000011001100","000011001101","000001101000","000001101001",
  "000001101010","000001101011","000011010010","000011010011","000011010100","000011010101","000011010110","000011010111","000001101100","000001101101","000011011010","000011011011","000001010100","000001010101","000001010110","000001010111",
  "000001100100","000001100101","000001010010","000001010011","000000100100","000000110111","000000111000","000000100111","000000101000","000001011000","000001011001","000000101011","000000101100","000001011010","000001100110","000001100111" };
static const char *WM[27] = { "11011","10010","010111","0110111","00110110","00110111","01100100","01100101","01101000","01100111","011001100","011001101","011010010","011010011","011010100",
  "011010101","011010110","011010111","011011000","011011001","011011010","011011011","010011000","010011001","010011010","011000","010011011" };
static const char *BM[27] = { "0000001111","000011001000","000011001001","000001011011","000000110011","000000110100","000000110101","0000001101100","0000001101101","0000001001010","0000001001011",
  "0000001001100","0000001001101","0000001110010","0000001110011","0000001110100","0000001110101","0000001110110","0000001110111","0000001010010","0000001010011","0000001010100",
  "0000001010101","0000001011010","0000001011011","0000001100100","0000001100101" };
static const char *XM[13] = { "00000001000","00000001100","00000001101","000000010010","000000010011","000000010100","000000010101","000000010110","000000010111","000000011100","000000011101","000000011110","000000011111" };
static int RT[2][1 << 13];   // [colour][13 bits peeked] -> len << 16 | run + 1; 0 = no code word
static void addcode(int c, const char *s, int run) {
  int l = (int)strlen(s), v = 0; for (int i = 0; i < l; i++) v = v << 1 | (s[i] - '0');
  int lo = v << (13 - l), n = 1 << (13 - l);
  for (int j = 0; j < n; j++) { if (RT[c][lo + j]) { fprintf(stderr, "code table is not prefix-free at %s\n", s); exit(3); } RT[c][lo + j] = l << 16 | (run + 1); }
}
static void buildtables(void) {
  for (int i = 0; i < 64; i++) { addcode(0, WT[i], i); addcode(1, BT[i], i); }
  for (int i = 0; i < 27; i++) { addcode(0, WM[i], 64 * (i + 1)); addcode(1, BM[i], 64 * (i + 1)); }
  for (int i = 0; i < 13; i++) { addcode(0, XM[i], 1792 + 64 * i); addcode(1, XM[i], 1792 + 64 * i); }
  // Kraft sums, for the log: terminating + make-up + extended per colour
}
static long gpos, gtot;
static unsigned peekb(int n) { unsigned v = 0; for (int i = 0; i < n; i++) { long p = gpos + i; v = v << 1 | (p < gtot ? (D[p >> 3] >> (7 - (p & 7))) & 1 : 0); } return v; }
static i64 g4_coverage[2][2561];
// one run of colour c (0 white, 1 black): make-up codes and then one terminating code. -> length, or -1 (fail reason in *why)
static long getrun(int c, const char **why) {
  long total = 0; int nmk = 0;
  for (;;) {
    unsigned pk = peekb(13); int e = RT[c][pk];
    if (!e) { *why = "run code not in T.6's tables"; return -1; }
    gpos += e >> 16; if (gpos > gtot) { *why = "data ran out inside a run"; return -1; }
    int r = (e & 0xffff) - 1; total += r; g4_coverage[c][r]++;
    if (r < 64) break;
    if (++nmk > 64) { *why = "more than 64 make-up codes"; return -1; }
    if (r == 2560) cnt("g4_makeup_2560", 1);
    if (nmk > 1 && r != 2560 && !(total - r >= 2560)) { /* a make-up after a make-up other than 2560 */ cnt("g4_two_makeups_not_2560", 1); }
    if (total > 1 << 20) { *why = "run over a million"; return -1; }
  }
  mx("g4_max_makeups_in_run", nmk);
  return total;
}
// the page coded again (T.6's coding procedure) must be the strip, byte for byte: a pixel the decode has wrong gives other code words
static u8 *EO; static long eb; static int CL[2][2561]; static unsigned CV[2][2561];
static void put(unsigned v, int n) { for (int i = n - 1; i >= 0; i--) { if ((v >> i) & 1) EO[eb >> 3] |= 0x80 >> (eb & 7); eb++; } }
static void putrun(int c, long n) { while (n >= 2560 + 64) { put(CV[c][2560], CL[c][2560]); n -= 2560; } if (n >= 64) { put(CV[c][n / 64 * 64], CL[c][n / 64 * 64]); n %= 64; } put(CV[c][n], CL[c][n]); }
static long chg(const u8 *row, long W, long x, int c) { while (x < W && (row ? row[x] : 0) == c) x++; return x; }
static int reencode(const u8 *img, long W, long H) {
  for (int c = 0; c < 2; c++) for (unsigned p = 0; p < 8192; p++) { int e = RT[c][p]; if (e) { int r = (e & 0xffff) - 1, l = e >> 16; CL[c][r] = l; CV[c][r] = p >> (13 - l); } }
  EO = calloc(1, (size_t)W * H * 2 + (size_t)H * 16 + 1024); eb = 0; if (!EO) return 0;   // no code word is over 13 bits: 16 bits a pixel and 128 a row always hold it
  for (long y = 0; y < H; y++) { const u8 *cur = img + y * W, *ref = y ? cur - W : NULL; long a0 = -1; int col = 0;
    while (a0 < W) { long a1 = chg(cur, W, a0 < 0 ? 0 : a0, col), b1 = a0 + 1;
      for (; b1 < W; b1++) { int v = ref ? ref[b1] : 0, pv = b1 && ref ? ref[b1 - 1] : 0; if (v != pv && v != col) break; }
      long b2 = b1 < W ? chg(ref, W, b1, !col) : W, d = a1 - b1;
      if (b2 < a1) { put(1, 4); a0 = b2; continue; }
      if (d >= -3 && d <= 3) { static const unsigned vv[7] = { 2, 2, 2, 1, 3, 3, 3 }; static const int vl[7] = { 7, 6, 3, 1, 3, 6, 7 }; put(vv[d + 3], vl[d + 3]); a0 = a1; col = !col; }
      else { long a2 = a1 < W ? chg(cur, W, a1, !col) : W; put(1, 3); putrun(col, a1 - (a0 < 0 ? 0 : a0)); putrun(!col, a2 - a1); a0 = a2; } } }
  put(0x001001, 24); long n = (eb + 7) / 8; int ok = n == L && !memcmp(EO, D, n); free(EO); return ok;
}
static long frow = -1, fnum; static int fhit; static const char *imgout;   // g4img, g4fault: the decoded page to a file; one V0 of row frow misread as VR1
// g4 W H [keyfile polarity]: key = packed rows MSB first, stride (W+7)/8, polarity 1 = a 1 bit is black, 0 = a 0 bit is black
static int rung4(long W, long Hh, const char *keyf, int pol) {
  buildtables();
  if (W < 1 || Hh < 1 || W > 20000 || Hh > 20000 || W * Hh > 120000000L) { fail("g4 size %ld x %ld refused", W, Hh); cnt("g4_size_refused", 1); return 1; }
  gpos = 0; gtot = L * 8; mx("g4_strip_bytes", L);
  int *ref = malloc(sizeof(int) * (W + 8)), *cur = malloc(sizeof(int) * (W + 8)); u8 *img = malloc((size_t)W * Hh);
  if (!ref || !cur || !img) { fail("memory"); return 2; }
  for (int i = 0; i < W + 8; i++) ref[i] = (int)W;       // the first row's reference line is white: no changing element
  long y = 0; const char *why = NULL; int bad = 0;
  for (; y < Hh && !bad; y++) {
    if (peekb(12) == 1) { cnt("g4_eofb_before_last_row", 1); fail("EOFB before row %ld of %ld", y, Hh); bad = 1; break; }
    long a0 = -1; int col = 0; long nc = 0; long bi = 0;
    while (a0 < W) {
      long j = bi > 0 ? bi - 1 : 0; while (!((j & 1) == col && ref[j] > a0)) j++;   // b1: the first changing element right of a0 whose colour is the opposite of a0's; the W sentinels end the search
      long b1 = ref[j] > W ? W : ref[j], b2 = ref[j + 1] > W ? W : ref[j + 1]; bi = j;
      unsigned pk = peekb(7); long na0; int nccol = col;
      if (pk >> 6) { gpos += 1; na0 = b1; if (y == frow && fnum-- == 0 && na0 + 1 < W) { na0++; fhit = 1; } nccol = !col; cnt("g4_mode_V0", 1); cur[nc++] = (int)na0; }
      else if ((pk >> 4) == 3) { gpos += 3; na0 = b1 + 1; nccol = !col; cnt("g4_mode_VR1", 1); cur[nc++] = (int)na0; }
      else if ((pk >> 4) == 2) { gpos += 3; na0 = b1 - 1; nccol = !col; cnt("g4_mode_VL1", 1); cur[nc++] = (int)na0; }
      else if ((pk >> 4) == 1) {
        gpos += 3; cnt("g4_mode_H", 1); long st = a0 < 0 ? 0 : a0;
        long r1 = getrun(col, &why); if (r1 < 0) { bad = 1; break; } long r2 = getrun(!col, &why); if (r2 < 0) { bad = 1; break; }
        if (a0 >= 0 && r1 == 0) cnt("g4_h_first_run_zero_mid_row", 1); if (r2 == 0) cnt("g4_h_second_run_zero", 1);
        long a1 = st + r1, a2 = a1 + r2;
        if (a2 > W) { cnt("g4_run_passes_width", 1); why = "horizontal runs pass the width"; bad = 1; break; }
        cur[nc++] = (int)a1; cur[nc++] = (int)a2; na0 = a2;
      }
      else if ((pk >> 3) == 1) { gpos += 4; na0 = b2; cnt("g4_mode_P", 1); }
      else if ((pk >> 1) == 3) { gpos += 6; na0 = b1 + 2; nccol = !col; cnt("g4_mode_VR2", 1); cur[nc++] = (int)na0; }
      else if ((pk >> 1) == 2) { gpos += 6; na0 = b1 - 2; nccol = !col; cnt("g4_mode_VL2", 1); cur[nc++] = (int)na0; }
      else if (pk == 3) { gpos += 7; na0 = b1 + 3; nccol = !col; cnt("g4_mode_VR3", 1); cur[nc++] = (int)na0; }
      else if (pk == 2) { gpos += 7; na0 = b1 - 3; nccol = !col; cnt("g4_mode_VL3", 1); cur[nc++] = (int)na0; }
      else if (pk == 1) { unsigned x = peekb(10); cnt(x == 0x00f ? "g4_uncompressed_mode" : "g4_extension_code", 1); why = "extension code"; bad = 1; break; }
      else { cnt("g4_code_not_in_tables", 1); why = "no mode code"; bad = 1; break; }
      if (gpos > gtot) { cnt("g4_data_ran_out", 1); why = "data ran out"; bad = 1; break; }
      if (na0 > W) { cnt("g4_changing_element_passes_width", 1); why = "changing element passes the width"; bad = 1; break; }
      if (na0 < a0 || na0 < 0) { cnt("g4_changing_element_backwards", 1); why = "changing element goes backwards"; bad = 1; break; }
      if (na0 == a0 && a0 >= 0 && nccol != col) { cnt("g4_zero_length_run_by_vertical", 1); }
      if (na0 == a0 && a0 >= 0) { cnt("g4_no_progress", 1); why = "a0 does not advance"; bad = 1; break; }
      if (nc > W + 2) { cnt("g4_too_many_changes", 1); why = "too many changes"; bad = 1; break; }
      a0 = na0; col = nccol;
    }
    if (bad) break;
    // the row closed: a0 == W. paint it, make it the reference
    { long x = 0; int c = 0; for (long i = 0; i < nc; i++) { long e = cur[i] > W ? W : cur[i]; if (e < x) e = x; memset(img + y * W + x, c, e - x); x = e; c = !c; }
      memset(img + y * W + x, c, W - x); }
    for (long i = 0; i < nc; i++) ref[i] = cur[i]; for (long i = nc; i < nc + 4 && i < W + 8; i++) ref[i] = (int)W;
    cnt("g4_rows_ok", 1);
  }
  if (bad) { cnt("g4_page_fail", 1); fail("row %ld of %ld: %s (bit %ld of %ld)", y, Hh, why ? why : "?", gpos, gtot); }
  else {
    cnt("g4_all_rows_ok", 1);
    if (peekb(24) != 0x001001) { cnt("g4_no_eofb_after_last_row", 1); fail("no EOFB after the last row"); bad = 1; }
    else {
      gpos += 24; long left = gtot - gpos; int nz = 0; for (long i = gpos; i < gtot; i++) if ((D[i >> 3] >> (7 - (i & 7))) & 1) nz = 1;
      char b[64]; snprintf(b, 64, "g4_pad_bits_after_eofb_%ld", left < 8 ? left : 8); cnt(b, 1);
      if (left >= 8) { cnt("g4_whole_byte_after_eofb", 1); bad = 1; fail("%ld bits after EOFB", left); }
      else if (nz) { cnt("g4_pad_bit_nonzero", 1); bad = 1; fail("non-zero pad bit"); }
      else cnt("g4_ends_exactly_on_eofb", 1);
    }
    if (!bad) cnt("g4_page_ok", 1); else cnt("g4_page_fail", 1);
  }
  if (!bad) cnt(reencode(img, W, Hh) ? "g4_coded_again_equals_the_strip" : "g4_coded_again_differs", 1);
  if (fhit) cnt("g4_fault_made", 1);
  if (!bad && imgout) { FILE *o = fopen(imgout, "wb"); if (!o || fwrite(img, 1, (size_t)W * Hh, o) != (size_t)W * Hh) { fail("image not written"); return 2; } fclose(o); }
  if (!bad && keyf) {
    FILE *f = fopen(keyf, "rb"); long stride = (W + 7) / 8; u8 *k = malloc(stride * Hh);
    if (!f || fread(k, 1, stride * Hh, f) != (size_t)(stride * Hh)) { fail("key unreadable or short"); return 2; } fclose(f);
    i64 d_even = 0, d_other = 0, d_black_in_dec_only = 0, nbl_dec = 0, nbl_key = 0;
    for (long yy = 0; yy < Hh; yy++) for (long x = 0; x < W; x++) {
      int kb = (k[yy * stride + x / 8] >> (7 - x % 8)) & 1; if (!pol) kb = !kb; int db = img[yy * W + x]; nbl_dec += db; nbl_key += kb;
      if (db != kb) { if (db) d_black_in_dec_only++; else if (!(x & 1) && !(yy & 1)) d_even++; else d_other++; }
    }
    cnt("g4_key_pixels", (i64)W * Hh); cnt("g4_key_black_in_key", nbl_key); cnt("g4_key_black_in_decode", nbl_dec);
    cnt("g4_key_diff_key_black_only_even_x_and_y", d_even); cnt("g4_key_diff_key_black_only_elsewhere", d_other); cnt("g4_key_diff_decode_black_only", d_black_in_dec_only);
    cnt("g4_key_diff_all", d_even + d_other + d_black_in_dec_only); free(k);
  }
  // coverage of the code tables
  { int dw = 0, db = 0; for (int r = 0; r <= 2560; r++) { if (g4_coverage[0][r]) dw++; if (g4_coverage[1][r]) db++; } mx("g4_distinct_white_codes_used", dw); mx("g4_distinct_black_codes_used", db); }
  free(ref); free(cur); free(img);
  return bad;
}
int main(int c, char **v) {
  if (c < 2) { fprintf(stderr, "usage: census 34720|34718|blc <hdr_off> < buf\n"); return 2; }
  long cap = 1L << 30; D = malloc(1 << 20); long n = 0, sz = 1 << 20; size_t r;
  while ((r = fread(D + n, 1, sz - n, stdin)) > 0) { n += r; if (n == sz) { if (sz >= cap) { fprintf(stderr, "input too large\n"); return 2; } sz *= 2; D = realloc(D, sz); } }
  L = n; int bad;
  if (!strcmp(v[1], "34720")) { dump = c > 2 && !strcmp(v[2], "dump"); bad = run34720(); }
  else if (!strcmp(v[1], "34718")) bad = run34718();
  else if (!strcmp(v[1], "g4img") && c > 4) { imgout = v[4]; bad = rung4(atol(v[2]), atol(v[3]), NULL, 0); }
  else if (!strcmp(v[1], "g4fault") && c > 6) { imgout = v[4]; frow = atol(v[5]); fnum = atol(v[6]); bad = rung4(atol(v[2]), atol(v[3]), NULL, 0); }
  else if (!strcmp(v[1], "g4") && c > 3) bad = rung4(atol(v[2]), atol(v[3]), c > 5 ? v[4] : NULL, c > 5 ? atoi(v[5]) : 0);
  else if (!strcmp(v[1], "blc") && c > 2) bad = blcimg(atol(v[2]), "blcimg");
  else { fprintf(stderr, "mode\n"); return 2; }
  if (!dump) flush();
  return bad ? 1 : 0;
}
