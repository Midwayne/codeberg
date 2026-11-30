#include "bench.h"
#include "codeberg/codeberg.h"

#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <sys/stat.h>

/* Load and save a real graph sidecar: what every warm start reads and every
 * watched change writes.
 *
 * usage: bench_graph_io <graph sidecar> [trials]
 * Saves go to "<graph>.bench" next to the input, which is removed after. */
static int compare_double(const void *a, const void *b) {
    double x = *(const double *)a;
    double y = *(const double *)b;
    return (x > y) - (x < y);
}

static long max_rss_kb(void) {
    struct rusage usage;
    getrusage(RUSAGE_SELF, &usage);
#if defined(__APPLE__)
    return usage.ru_maxrss / 1024;
#else
    return usage.ru_maxrss;
#endif
}

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: %s <graph> [trials]\n", argv[0]);
        return 2;
    }
    int trials = argc > 2 ? atoi(argv[2]) : 5;
    if (trials < 1 || trials > 64) {
        trials = 5;
    }

    char out[4096];
    snprintf(out, sizeof(out), "%s.bench", argv[1]);

    long rss_before = max_rss_kb();
    double load[64];
    double save[64];
    for (int t = 0; t < trials; t++) {
        cberg_graph *graph = NULL;
        cberg_bench_timer timer;
        cberg_bench_start(&timer);
        if (cberg_graph_load(argv[1], &graph) != CBERG_OK) {
            fprintf(stderr, "could not load '%s'\n", argv[1]);
            return 1;
        }
        cberg_bench_stop(&timer);
        load[t] = cberg_bench_seconds(&timer) * 1e3;

        cberg_bench_start(&timer);
        if (cberg_graph_save(graph, out) != CBERG_OK) {
            fprintf(stderr, "could not save '%s'\n", out);
            return 1;
        }
        cberg_bench_stop(&timer);
        save[t] = cberg_bench_seconds(&timer) * 1e3;

        if (t == 0) {
            printf("graph loaded peak RSS +%.1f MB\n", (double)(max_rss_kb() - rss_before) / 1024.0);
        }
        cberg_graph_free(graph);
    }

    struct stat sb;
    double saved_mb = stat(out, &sb) == 0 ? (double)sb.st_size / 1e6 : 0.0;
    remove(out);

    qsort(load, (size_t)trials, sizeof(double), compare_double);
    qsort(save, (size_t)trials, sizeof(double), compare_double);
    printf("graph load   median %8.1f ms  (%d trials)\n", load[trials / 2], trials);
    printf("graph save   median %8.1f ms  (%d trials)\n", save[trials / 2], trials);
    printf("graph saved size    %8.2f MB\n", saved_mb);
    return 0;
}
