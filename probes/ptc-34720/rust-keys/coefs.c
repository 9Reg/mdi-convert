/* Reference hashes of every 34720 page under argv[1]; same key line as the Rust media test. */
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
static uint64_t fnv(uint64_t h, const int32_t *v, size_t n) {
    for (size_t i = 0; i < n; i++) { uint32_t x = (uint32_t)v[i]; for (int k = 0; k < 4; k++) { h ^= (x >> 8 * k) & 255; h *= 0x100000001b3ull; } }
    return h;
}
int main(int ac, char **av) {
    walk(av[1]); long pages = 0;
    for (int i = 0; i < nf; i++) {
        size_t n; u8 *f = slurp(files[i], &n); if (!f) continue;
        if (n < 8 || memcmp(f, "EP*", 4)) { free(f); continue; }
        for (int pg = 0;; pg++) {
            Ifd d; if (!ifd(f, n, pg, &d)) break;
            if (tag(&d, 259, 0, 0) != 34720) continue;
            Page q; if (!decode(files[i], pg, &q)) { printf("%zu %d decode-failed\n", n, pg + 1); continue; }
            uint64_t h = 0xcbf29ce484222325ull;
            for (int c = 0; c < q.comps && c < 3; c++) { h = fnv(h, q.A[c], (size_t)q.nb * q.mw[c] * 16); h = fnv(h, q.P[c], (size_t)q.nb * q.mw[c] * 256); }
            printf("%zu %d %d %d %d %d %016llx bad %d\n", n, pg + 1, q.W, q.H, q.comps, (int)q.hdr, (unsigned long long)h, q.bad);
            freepage(&q); pages++;
        }
        free(f);
    }
    fprintf(stderr, "pages %ld\n", pages);
    return 0;
}
