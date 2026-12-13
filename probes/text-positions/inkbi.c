/* cc -O2 -I <folder of refusals.c> -o inkbi inkbi.c ; inkbi 34718|4 W H <boxes> <temp file> < strip (refusals.c: probes/census, branch
 * mdi-30/raster-census). For 34718 only BLCR pages. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#define main refusals_main
#define free(p) ((void)(p))
#define printf(...) ((void)0)
#include "refusals.c"
#undef printf
#undef free
#undef main
#include "score.h"
int main(int ac, char **v) {
    long W = atol(v[2]), H = atol(v[3]); long n = 0; D = malloc(1 << 26); n = fread(D, 1, 1 << 26, stdin); L = n;
    unsigned char *g = calloc(W * H, 1);
    if (!strcmp(v[1], "4")) {
        imgout = v[5]; if (rung4(W, H, NULL, 0)) { printf("refused\n"); return 1; }
        FILE *f = fopen(v[5], "rb"); if (!f || fread(g, 1, W * H, f) != (size_t)(W * H)) { printf("short\n"); return 1; } fclose(f);
    } else {
        if (memcmp(D + 26, "BLCR", 4)) { printf("blct\n"); return 1; }
        if (run34718()) { printf("refused\n"); return 1; }
        for (long y = 0; y < H; y++) memcpy(g + y * W, im + y * (long)P, W);
    }
    score(g, W, H, v[4]); return 0;
}
