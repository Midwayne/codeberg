#include "bench.h"
#include "codeberg/codeberg.h"
#include "../src/graph/import_cache.h"

#include <stdio.h>
#include <stdlib.h>

/* Import resolution on a real saved graph: the full pass a cold or first
 * post-restart change pays, and the per-edit pass the watch loop runs.
 *
 * usage: bench_resolve <graph sidecar> <repository root> [trials] [resolved out]
 * The optional output path saves the resolved graph so two builds can be
 * compared byte for byte.
 * Point it at an index the indexer built for that root, e.g.
 * ~/.codeberg/projects/<id>/index/<name>.usearch.<hash>.graph. */
static int load(const char *path, cberg_graph **out) {
    if (cberg_graph_load(path, out) != CBERG_OK) {
        fprintf(stderr, "could not load graph '%s'\n", path);
        return 0;
    }
    return 1;
}

static int compare_double(const void *a, const void *b) {
    double x = *(const double *)a;
    double y = *(const double *)b;
    return (x > y) - (x < y);
}

int main(int argc, char **argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: %s <graph> <root> [trials]\n", argv[0]);
        return 2;
    }
    int trials = argc > 3 ? atoi(argv[3]) : 5;
    if (trials < 1 || trials > 64) {
        trials = 5;
    }

    double full[64];
    double incremental[64];
    for (int t = 0; t < trials; t++) {
        cberg_graph *graph = NULL;
        if (!load(argv[1], &graph)) {
            return 1;
        }

        cberg_import_cache *cache = NULL;
        cberg_bench_timer timer;
        cberg_bench_start(&timer);
        if (cberg_graph_resolve_cached(graph, argv[2], &cache) != CBERG_OK) {
            return 1;
        }
        cberg_bench_stop(&timer);
        full[t] = cberg_bench_seconds(&timer) * 1e3;

        cberg_bench_start(&timer);
        if (cberg_graph_resolve_cached(graph, argv[2], &cache) != CBERG_OK) {
            return 1;
        }
        cberg_bench_stop(&timer);
        incremental[t] = cberg_bench_seconds(&timer) * 1e3;

        if (t == 0 && argc > 4 && cberg_graph_save(graph, argv[4]) != CBERG_OK) {
            fprintf(stderr, "could not save resolved graph '%s'\n", argv[4]);
            return 1;
        }

        cberg_import_cache_free(cache);
        cberg_graph_free(graph);
    }

    qsort(full, (size_t)trials, sizeof(double), compare_double);
    qsort(incremental, (size_t)trials, sizeof(double), compare_double);
    printf("resolve full         median %8.1f ms  (%d trials)\n", full[trials / 2], trials);
    printf("resolve incremental  median %8.1f ms  (%d trials)\n", incremental[trials / 2], trials);
    return 0;
}
