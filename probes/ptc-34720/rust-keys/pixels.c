/* px <media dir> <shard> <shards>: for every 34720 page whose index (over all files, in walk order) is shard modulo shards, the FNV-1a-64 of the C
 * reference's pixels (RGB, or grey with one component), rows top first; and where Microsoft's TIFF has the page, the pixels compared with it.
 * Line: file size, page from 1, W, H, comps, hash, keyed 0/1, pixels wrong, bad. No name is printed. */
#include <dirent.h>
#include <sys/stat.h>
#include "../ptcfull.h"

static char **files; static int nf, cap;
static void walk(const char *d) {
    DIR *D = opendir(d); if (!D) return; struct dirent *e;
    while ((e = readdir(D))) {
        if (e->d_name[0] == '.' && (!e->d_name[1] || (e->d_name[1] == '.' && !e->d_name[2]))) continue;
        char *p = malloc(strlen(d) + strlen(e->d_name) + 2); sprintf(p, "%s/%s", d, e->d_name);
        struct stat st; if (stat(p, &st)) { free(p); continue; }
        if (S_ISDIR(st.st_mode)) { walk(p); free(p); }
        else if (S_ISREG(st.st_mode)) { if (nf == cap) files = realloc(files, sizeof *files * (cap = cap ? 2 * cap : 1024)); files[nf++] = p; }
        else free(p);
    }
    closedir(D);
}
static int cmp(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }
static u8 lev(int v) { v = (v >> 8) + 128; return v < 0 ? 0 : v > 255 ? 255 : v; }
int main(int ac, char **av) {
    if (ac < 4) return 1;
    walk(av[1]); qsort(files, nf, sizeof *files, cmp); long pages = 0, at = 0; int sh = atoi(av[2]), shs = atoi(av[3]); VF = 1;
    for (int i = 0; i < nf; i++) {
        u8 four[4]; FILE *F = fopen(files[i], "rb"); if (!F) continue; size_t got = fread(four, 1, 4, F); fclose(F); if (got != 4 || memcmp(four, "EP*", 4)) continue;
        size_t n; u8 *f = slurp(files[i], &n); if (!f || n < 8) { free(f); continue; }
        for (int pg = 0;; pg++) {
            Ifd d; if (!ifd(f, n, pg, &d)) break;
            if (tag(&d, 259, 0, 0) != 34720) continue;
            if (at++ % shs != sh) continue;
            Page q; if (!decode(files[i], pg, &q)) { printf("%zu %d decode-failed\n", n, pg + 1); continue; }
            char k[4096], *sl = strrchr(files[i], '/'), *dot = strrchr(files[i], '.');
            int W = 0, H = 0, spp = 0; u8 *K = 0;
            if (sl && dot > sl) { snprintf(k, sizeof k, "%.*s/mdi2tif/%.*s.tif", (int)(sl - files[i]), files[i], (int)(dot - sl - 1), sl + 1); K = key(k, pg, &W, &H, &spp); }
            if (K && (W != q.W || H != q.H)) { free(K); K = 0; }
            if (q.comps != 3) { free(K); K = 0; }
            int32_t *V[3] = {0}; int hp, wp[3];
            for (int c = 0; c < q.comps && c < 3; c++) { I *p = plane(&q, c, &hp, &wp[c]); V[c] = malloc(4l * hp * wp[c]); for (long j = 0; j < (long)hp * wp[c]; j++) V[c][j] = (p[j] + 1024) >> 11; free(p); }
            uint64_t h = 0xcbf29ce484222325ull; long wrong = 0; int last = q.W / 2 - 1;
            for (int y = 0; y < q.H; y++) for (int x = 0; x < q.W; x++) {
                long r = q.H - 1 - y; int Y = V[0][r * wp[0] + x]; u8 o[3]; int no = 1;
                if (q.comps == 3) {
                    int j = x / 2, m = x & 1 ? j + 1 : j - 1; if (m < 0) m = 0; if (m > last) m = last; if (j > last) j = last;
                    const int32_t *v1 = V[1] + r * wp[1], *v2 = V[2] + r * wp[2]; int co = (3 * v1[j] + v1[m] + 2) >> 2, cg = (3 * v2[j] + v2[m] + 2) >> 2;
                    o[0] = lev(Y + co - cg); o[1] = lev(Y + cg); o[2] = lev(Y - co - cg); no = 3;
                } else o[0] = lev(Y);
                for (int c = 0; c < no; c++) { h ^= o[c]; h *= 0x100000001b3ull; }
                if (K) { const u8 *kp = K + ((size_t)y * q.W + x) * spp; int e = 0; for (int c = 0; c < 3; c++) e |= o[c] != kp[spp == 3 ? c : 0]; wrong += e; }
            }
            uint32_t mk = 0; tag(&d, 37686, 0, &mk);
            printf("%u %d %d %d %d %016llx %d %ld %d %d\n", tag(&d, 273, 0, 0) + tag(&d, 279, 0, 0), pg + 1, q.W, q.H, q.comps, (unsigned long long)h, K != 0, wrong, q.bad, mk > 0); fflush(stdout);
            for (int c = 0; c < 3; c++) free(V[c]);
            free(K); freepage(&q); pages++;
        }
        free(f);
    }
    fprintf(stderr, "shard %d: %ld pages\n", sh, pages);
    return 0;
}
