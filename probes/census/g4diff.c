// g4diff.c: what the pixels are that differ between the code 4 pages (refusals.c g4img) and Microsoft's converter (its own code 4 strip, g4img too).
// Counts only. g4diff MODE <page> <key> <W> <H> [<page> <key> <W> <H>]...   (at most 16 pages; a page is one byte a pixel, 1 = black)
//   shape          per page: counts by sign and parity, shifts by a pixel, edges, runs along rows and columns; and the black pixels the key has white against their changed neighbours
//   thr R          is key = black where rank[y % 4][x % 4] < t, one t for each pattern of the (2R+1)^2 pixels round it? rank = the 4 x 4 Bayer order, and 8 random orders as controls
//   loo R SYM      each differing pixel foretold from the pixels of the same pattern on the OTHER pages (SYM 1: turned and mirrored patterns count as one)
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
typedef uint8_t u8; typedef uint64_t u64;
static u8 *M, *K; static int W, H, np, R = 2, sym; static char **pg;
static u8 *load(const char *p) { FILE *f = fopen(p, "rb"); u8 *b = malloc((size_t)W * H); if (!f || fread(b, 1, (size_t)W * H, f) != (size_t)W * H) { fprintf(stderr, "page unreadable\n"); exit(2); } fclose(f); return b; }
static void page(int i) { free(M); free(K); W = atoi(pg[4 * i + 2]); H = atoi(pg[4 * i + 3]); if (W < 1 || H < 1 || W > 20000 || H > 20000) exit(2); M = load(pg[4 * i]); K = load(pg[4 * i + 1]); }
static int at(const u8 *p, int x, int y) { return x < 0 || y < 0 || x >= W || y >= H ? 0 : p[(size_t)y * W + x]; }
#define M_(x, y) at(M, x, y)
#define D_(x, y) (at(M, x, y) != at(K, x, y))
static const int BAYER[16] = { 0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5 };
static int cls(int x, int y) { return M_(x, y) ? 2 : (x & 1) || (y & 1) ? 1 : 0; }
static const char *CN[3] = { "key black, page white, even x and y", "key black, page white, elsewhere", "key white, page black" };
static u64 pat(int x, int y) { u64 best = ~0ull; for (int s = 0; s < (sym ? 8 : 1); s++) { u64 k = 0;
  for (int j = -R; j <= R; j++) for (int i = -R; i <= R; i++) { int a = s & 1 ? -i : i, b = s & 2 ? -j : j; if (s & 4) { int t = a; a = b; b = t; } k = k * 2 + M_(x + a, y + b); } if (k < best) best = k; } return best + 1; }
typedef struct { u64 k; unsigned n[16][2][16]; } E;   // per pattern: page, key value, rank -> count
#define TN (1u << 18)
static E *T;
static E *find(u64 k, int add) { u64 h = (k * 0x9E3779B97F4A7C15ull) >> 46; while (T[h].k && T[h].k != k) h = (h + 1) & (TN - 1); if (!T[h].k) { if (!add) return NULL; T[h].k = k; } return T + h; }
static long collect(void) { long pats = 0; T = calloc(TN, sizeof(E)); if (!T) exit(2);      // only patterns that hold a differing pixel
  for (int pass = 0; pass < 2; pass++) for (int i = 0; i < np; i++) { page(i);
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) { if (!pass && !D_(x, y)) continue; E *e = find(pat(x, y), 0);
      if (!pass) { if (!e) { find(pat(x, y), 1); if (++pats > TN * 3 / 4) { puts("table full"); exit(2); } } } else if (e) e->n[i][at(K, x, y)][BAYER[(y & 3) * 4 + (x & 3)]]++; } }
  return pats; }
static void shape(void) { long nb[5][2] = { { 0 } };
  for (int i = 0; i < np; i++) { page(i); long c[2][4] = { { 0 } }, sh[9], edge = 0, r2 = 0, v2 = 0; int mh = 0, mv = 0, mr = 0, mc = 0;
    for (int y = 0; y < H; y++) { int q = 0, n = 0; for (int x = 0; x < W; x++) { int d = D_(x, y); if (d) c[M_(x, y)][(y & 1) * 2 + (x & 1)]++; edge += d && (!x || !y || x == W - 1 || y == H - 1); n += d; q = d ? q + 1 : 0; if (q > mh) mh = q; if (q == 2) r2++; } if (n > mr) mr = n; }
    for (int x = 0; x < W; x++) { int q = 0, n = 0; for (int y = 0; y < H; y++) { int d = D_(x, y); n += d; q = d ? q + 1 : 0; if (q > mv) mv = q; if (q == 2) v2++; } if (n > mc) mc = n; }
    for (int s = 0; s < 9; s++) { sh[s] = 0; for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) sh[s] += M_(x - (s % 3 - 1), y - (s / 3 - 1)) != at(K, x, y); }
    printf("page %d: key black only, by (y, x) parity 00 01 10 11: %ld %ld %ld %ld; key white only: %ld %ld %ld %ld; on the page's edge %ld; longest run along a row %d (%ld of 2 or more), a column %d (%ld); most on one row %d, one column %d\n   differing at shifts (-1,-1) .. (1,1):",
      i, c[0][0], c[0][1], c[0][2], c[0][3], c[1][0], c[1][1], c[1][2], c[1][3], edge, mh, r2, mv, v2, mr, mc);
    for (int s = 0; s < 9; s++) printf(" %ld", sh[s]); puts("");
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) if (M_(x, y) && BAYER[(y & 3) * 4 + (x & 3)] >= 7) { int n = D_(x - 1, y) + D_(x + 1, y) + D_(x, y - 1) + D_(x, y + 1); nb[n][0]++; nb[n][1] += D_(x, y); } }
  printf("page-black pixels at ranks 7-15, key white / all, by how many of the 4 neighbours differ:"); for (int n = 0; n < 5; n++) printf(" %d: %ld/%ld", n, nb[n][1], nb[n][0]); puts(""); }
static void thr(void) { long pats = collect(), pos[3][16] = { { 0 } }; unsigned seed = 12345;
  for (int i = 0; i < np; i++) { page(i); for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) if (D_(x, y)) pos[cls(x, y)][(y & 3) * 4 + (x & 3)]++; }
  for (int q = 0; q < 3; q++) { printf("%s, by (y mod 4) / (x mod 4):", CN[q]); for (int i = 0; i < 16; i++) printf(" %ld%s", pos[q][i], i % 4 == 3 && i < 15 ? " /" : ""); puts(""); }
  for (int trial = 0; trial < 9; trial++) { int P[16]; for (int i = 0; i < 16; i++) P[i] = i; if (trial) for (int i = 15; i > 0; i--) { seed = seed * 1103515245u + 12345; int j = (seed >> 16) % (i + 1), t = P[i]; P[i] = P[j]; P[j] = t; }
    long err = 0, all = 0; for (u64 h = 0; h < TN; h++) if (T[h].k) { long n[2][16] = { { 0 } }, best = 1L << 60; for (int p = 0; p < np; p++) for (int c = 0; c < 2; c++) for (int i = 0; i < 16; i++) n[c][P[i]] += T[h].n[p][c][i];
      for (int t = 0; t <= 16; t++) { long e = 0; for (int i = 0; i < 16; i++) e += i < t ? n[0][i] : n[1][i]; if (e < best) best = e; } err += best; for (int i = 0; i < 16; i++) all += n[0][i] + n[1][i]; }
    printf("%s: %ld patterns hold a differing pixel, %ld pixels have one of them, %ld are off the pattern's one threshold\n", trial ? "random order" : "Bayer order", pats, all, err); } }
static void loo(void) { collect(); long r[3][5] = { { 0 } };
  for (int p = 0; p < np; p++) { page(p); for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) if (D_(x, y)) { E *e = find(pat(x, y), 0); int rk = BAYER[(y & 3) * 4 + (x & 3)], kv = at(K, x, y); long b = 0, w = 0, any = 0;
      for (int q = 0; q < np; q++) if (q != p) for (int i = 0; i < 16; i++) { any += e->n[q][0][i] + e->n[q][1][i]; if (i >= rk) b += e->n[q][1][i]; if (i <= rk) w += e->n[q][0][i]; }
      r[cls(x, y)][!any ? 0 : !b && !w ? 1 : b && w ? 2 : (b > 0) == kv ? 3 : 4]++; } }
  for (int q = 0; q < 3; q++) printf("%s: pattern on no other page %ld, there but not deciding %ld, both ways %ld, foretold right %ld, wrong %ld\n", CN[q], r[q][0], r[q][1], r[q][2], r[q][3], r[q][4]); }
int main(int c, char **v) { int a = 2; if (c < 2) return 2; if (!strcmp(v[1], "thr") && c > 2) { R = atoi(v[2]); a = 3; } if (!strcmp(v[1], "loo") && c > 3) { R = atoi(v[2]); sym = atoi(v[3]); a = 4; }
  np = (c - a) / 4; pg = v + a; if (R < 1 || R > 3 || np < 1 || np > 16) return 2;
  if (!strcmp(v[1], "shape")) shape(); else if (!strcmp(v[1], "thr")) thr(); else if (!strcmp(v[1], "loo")) loo(); else return 2; return 0; }
