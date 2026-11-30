/* A cold index parses files on several threads; the result must match a
 * single-threaded pass exactly: same chunks, same ids, same order, same
 * graph. Unreadable files are skipped the same way. */
#include "indexer.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int failures;

#define CHECK(cond, msg)                                                    \
    do {                                                                    \
        if (!(cond)) {                                                      \
            fprintf(stderr, "FAIL: %s (%s:%d)\n", msg, __FILE__, __LINE__); \
            failures++;                                                     \
        }                                                                   \
    } while (0)

#define FILES 200

static char root[256];

static void write_fixtures(void) {
    for (int d = 0; d < 10; d++) {
        char dir[300];
        snprintf(dir, sizeof(dir), "%s/pkg%d", root, d);
        mkdir(dir, 0755);
    }

    for (int i = 0; i < FILES; i++) {
        char path[400];
        snprintf(path, sizeof(path), "%s/pkg%d/m%d.ts", root, i % 10, i);
        FILE *f = fopen(path, "w");
        if (f == NULL) {
            CHECK(0, "write fixture");
            return;
        }

        int next = (i + 1) % FILES;
        fprintf(f, "import { f%d } from '../pkg%d/m%d';\n", next, next % 10, next);
        fprintf(f, "export function f%d(x: number) { return f%d(x) + %d; }\n", i, next, i);
        fprintf(f, "export class C%d { run() { return f%d(1); } }\n", i, i);
        fclose(f);
    }
}

/* Bootstraps once with `threads` parse threads; returns the engine open. */
static int index_with(cberg_engine *eng, const char *threads) {
    setenv("CBERG_PARSE_THREADS", threads, 1);
    if (cberg_engine_open(eng) != CBERG_OK || eng->repos_len != 1) {
        CHECK(0, "engine opens");
        return 0;
    }

    CHECK(cberg_repo_bootstrap(eng->repos[0]) == CBERG_OK, "bootstrap");
    CHECK(cberg_repo_ready(eng->repos[0]), "repo ready");
    return 1;
}

static void compare_tables(const cberg_repo *a, const cberg_repo *b) {
    size_t len = cberg_chunk_table_len(a->table);
    CHECK(len > FILES, "every file is chunked");
    CHECK(len == cberg_chunk_table_len(b->table), "same chunk count");
    if (len != cberg_chunk_table_len(b->table)) {
        return;
    }

    size_t differing = 0;
    for (size_t i = 0; i < len; i++) {
        const cberg_stored_chunk *x = cberg_chunk_table_at(a->table, i);
        const cberg_stored_chunk *y = cberg_chunk_table_at(b->table, i);
        if (x->id != y->id || strcmp(x->chunk.key, y->chunk.key) != 0 ||
            memcmp(x->chunk.content_hash, y->chunk.content_hash, CBERG_HASH_LEN) != 0) {
            differing++;
        }
    }
    CHECK(differing == 0, "chunks keep the same ids, keys, and order");

    size_t nodes_a = 0, refs_a = 0, nodes_b = 0, refs_b = 0;
    cberg_graph_counts(a->graph, &nodes_a, &refs_a);
    cberg_graph_counts(b->graph, &nodes_b, &refs_b);
    CHECK(nodes_a == nodes_b && refs_a == refs_b, "same graph");
}

int main(void) {
    char tmpl[] = "/tmp/cberg-pool-XXXXXX";
    if (mkdtemp(tmpl) == NULL) {
        return 1;
    }
    snprintf(root, sizeof(root), "%s", tmpl);
    write_fixtures();

    char socket_path[256];
    snprintf(socket_path, sizeof(socket_path), "/tmp/cberg-pool-%d.sock", (int)getpid());
    char roots[400];
    snprintf(roots, sizeof(roots), "solo\t%s\n", root);

    unsetenv("CBERG_MODEL");
    unsetenv("CBERG_INDEX_PATH");
    unsetenv("CODEBERG_ROOT");
    setenv("CBERG_SOCKET", socket_path, 1);
    setenv("CODEBERG_ROOTS", roots, 1);

    cberg_engine single;
    cberg_engine pooled;
    if (index_with(&single, "1")) {
        if (index_with(&pooled, "4")) {
            compare_tables(single.repos[0], pooled.repos[0]);
            cberg_engine_close(&pooled);
        }
        cberg_engine_close(&single);
    }

    char cleanup[300];
    snprintf(cleanup, sizeof(cleanup), "rm -rf %s", tmpl);
    (void)system(cleanup);
    unlink(socket_path);
    unsetenv("CBERG_PARSE_THREADS");

    if (failures == 0) {
        printf("ok - parse pool\n");
        return 0;
    }
    return 1;
}
