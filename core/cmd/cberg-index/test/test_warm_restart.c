/* A warm restart over an unchanged tree must not redo or rewrite work: the
 * persisted chunk table and graph already hold every chunk and resolved
 * import. Real changes, including ones applied outside the watch loop's own
 * save, must still reach disk by shutdown. */
#include "indexer.h"
#include "indexer_internal.h"
#include "statutil.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

static int failures;

#define CHECK(cond, msg)                                                    \
    do {                                                                    \
        if (!(cond)) {                                                      \
            fprintf(stderr, "FAIL: %s (%s:%d)\n", msg, __FILE__, __LINE__); \
            failures++;                                                     \
        }                                                                   \
    } while (0)

typedef struct {
    int64_t chunks;
    int64_t graph;
    int64_t manifest;
} sidecar_times;

static char root[256];
static char index_dir[512];
static char sidecar_base[600];

static void write_file(const char *rel, const char *body) {
    char path[512];
    snprintf(path, sizeof(path), "%s/%s", root, rel);

    FILE *f = fopen(path, "w");
    CHECK(f != NULL, "write fixture");
    if (f == NULL) {
        return;
    }

    fputs(body, f);
    fclose(f);
}

static int64_t mtime_of(const char *suffix) {
    char path[700];
    snprintf(path, sizeof(path), "%s%s", sidecar_base, suffix);

    struct stat sb;
    if (stat(path, &sb) != 0) {
        return 0;
    }
    return CBERG_STAT_MTIME_NS(sb);
}

static sidecar_times sidecars(void) {
    sidecar_times t = {.chunks = mtime_of(".chunks"), .graph = mtime_of(".graph"), .manifest = mtime_of(".manifest")};
    return t;
}

static int same_time(int64_t a, int64_t b) {
    return a == b && a != 0;
}

/* Finds the sidecar base ("<index>.<roothash>") the engine derived. */
static void find_sidecar_base(void) {
    char cmd[700];
    snprintf(cmd, sizeof(cmd), "ls %s/*.chunks 2>/dev/null", index_dir);

    FILE *p = popen(cmd, "r");
    char line[600] = {0};
    if (p != NULL && fgets(line, sizeof(line), p) != NULL) {
        char *dot = strstr(line, ".chunks");
        if (dot != NULL) {
            *dot = '\0';
        }
        snprintf(sidecar_base, sizeof(sidecar_base), "%s", line);
    }
    if (p != NULL) {
        pclose(p);
    }
}

static int imports_resolved(cberg_repo *r) {
    const cberg_graph_node *nodes[8];
    size_t n = 0;
    if (cberg_graph_find_nodes(r->graph, NULL, CBERG_GNODE_MASK(CBERG_GNODE_FILE), "app.ts", nodes, 8, &n) != CBERG_OK || n == 0) {
        return 0;
    }

    cberg_graph_edge edges[8];
    size_t ne = 0;
    if (cberg_graph_edges_from(r->graph, nodes[0]->id, CBERG_GEDGE_IMPORTS, edges, 8, &ne) != CBERG_OK) {
        return 0;
    }

    for (size_t i = 0; i < ne; i++) {
        const cberg_graph_node *dst = cberg_graph_node_by_id(r->graph, edges[i].dst);
        if (dst != NULL && dst->kind == CBERG_GNODE_FILE && edges[i].resolution == CBERG_GRES_IMPORT) {
            return 1;
        }
    }
    return 0;
}

/* Opens the engine and bootstraps its single repo; returns NULL on failure. */
static cberg_repo *start(cberg_engine *eng) {
    if (cberg_engine_open(eng) != CBERG_OK || eng->repos_len != 1) {
        CHECK(0, "engine opens");
        return NULL;
    }

    cberg_repo *r = eng->repos[0];
    CHECK(cberg_repo_bootstrap(r) == CBERG_OK, "bootstrap");
    CHECK(cberg_repo_ready(r), "repo ready");
    return r;
}

static void pause_for_mtime(void) {
    struct timespec ts = {.tv_sec = 0, .tv_nsec = 20 * 1000000L};
    nanosleep(&ts, NULL);
}

static void test_unchanged_restart(void) {
    cberg_engine eng;
    cberg_repo *r = start(&eng);
    if (r == NULL) {
        return;
    }
    size_t chunks = cberg_chunk_table_len(r->table);
    CHECK(imports_resolved(r), "cold start resolves the relative import");
    cberg_engine_close(&eng);

    find_sidecar_base();
    sidecar_times before = sidecars();
    pause_for_mtime();

    r = start(&eng);
    if (r == NULL) {
        return;
    }
    CHECK(cberg_chunk_table_len(r->table) == chunks, "warm start restores every chunk");
    CHECK(imports_resolved(r), "warm start keeps the resolved import");
    cberg_engine_close(&eng);

    sidecar_times after = sidecars();
    CHECK(same_time(before.chunks, after.chunks), "unchanged restart leaves the chunk table untouched");
    CHECK(same_time(before.graph, after.graph), "unchanged restart leaves the graph untouched");
    CHECK(same_time(before.manifest, after.manifest), "unchanged restart leaves the manifest untouched");
}

static void test_changed_restart(void) {
    write_file("util.ts", "export function add(a: number, b: number) { return a + b; }\n"
                          "export function sub(a: number, b: number) { return a - b; }\n");
    sidecar_times before = sidecars();
    pause_for_mtime();

    cberg_engine eng;
    cberg_repo *r = start(&eng);
    if (r == NULL) {
        return;
    }
    CHECK(imports_resolved(r), "import stays resolved after a changed restart");
    size_t chunks = cberg_chunk_table_len(r->table);
    cberg_engine_close(&eng);

    sidecar_times after = sidecars();
    CHECK(!same_time(before.chunks, after.chunks), "changed restart persists the chunk table");
    CHECK(!same_time(before.graph, after.graph), "changed restart persists the graph");

    /* Apply a change directly (no watch-loop save): shutdown must persist it. */
    write_file("extra.ts", "export function mul(a: number, b: number) { return a * b; }\n");
    r = start(&eng);
    if (r == NULL) {
        return;
    }
    sidecar_times applied = sidecars();
    pause_for_mtime();

    char *rechunk[] = {"extra.ts"};
    CHECK(repo_apply_path_changes(r, rechunk, 1, NULL, 0) == CBERG_OK, "apply change");
    CHECK(cberg_chunk_table_len(r->table) > chunks, "applied change adds chunks");
    cberg_engine_close(&eng);

    sidecar_times closed = sidecars();
    CHECK(!same_time(applied.chunks, closed.chunks), "shutdown persists an unsaved chunk change");
    CHECK(!same_time(applied.graph, closed.graph), "shutdown persists an unsaved graph change");
}

/* A graph snapshot in an older format is rewritten once, so later starts
 * read the current, smaller format even when no file changes. */
static void test_outdated_graph_upgrades(void) {
    char path[700];
    snprintf(path, sizeof(path), "%s.graph", sidecar_base);

    FILE *f = fopen(path, "wb");
    CHECK(f != NULL, "write old graph snapshot");
    if (f == NULL) {
        return;
    }
    const uint32_t version = 4;
    const uint64_t empty = 0;
    fwrite("CBG1", 1, 4, f);
    fwrite(&version, sizeof version, 1, f);
    fwrite(&empty, sizeof empty, 1, f);
    fwrite(&empty, sizeof empty, 1, f);
    fclose(f);

    cberg_engine eng;
    if (start(&eng) != NULL) {
        cberg_engine_close(&eng);
    }

    uint32_t written = 0;
    f = fopen(path, "rb");
    if (f != NULL) {
        fseek(f, 4, SEEK_SET);
        CHECK(fread(&written, sizeof written, 1, f) == 1, "read graph version");
        fclose(f);
    }
    CHECK(written > version, "old graph snapshot is rewritten in the current format");
}

int main(void) {
    char tmpl[] = "/tmp/cberg-warm-XXXXXX";
    if (mkdtemp(tmpl) == NULL) {
        return 1;
    }
    snprintf(root, sizeof(root), "%s/src", tmpl);
    snprintf(index_dir, sizeof(index_dir), "%s/index", tmpl);
    mkdir(root, 0755);
    mkdir(index_dir, 0755);

    write_file("util.ts", "export function add(a: number, b: number) { return a + b; }\n");
    write_file("app.ts", "import { add } from './util';\nexport function main() { return add(1, 2); }\n");

    char socket_path[256];
    snprintf(socket_path, sizeof(socket_path), "/tmp/cberg-warm-%d.sock", (int)getpid());
    char index_path[600];
    snprintf(index_path, sizeof(index_path), "%s/repo.usearch", index_dir);
    char roots[600];
    snprintf(roots, sizeof(roots), "solo\t%s\n", root);

    unsetenv("CBERG_MODEL");
    unsetenv("CODEBERG_ROOT");
    setenv("CBERG_INDEX_PATH", index_path, 1);
    setenv("CBERG_SOCKET", socket_path, 1);
    setenv("CODEBERG_ROOTS", roots, 1);

    test_unchanged_restart();
    test_changed_restart();
    test_outdated_graph_upgrades();

    char cleanup[300];
    snprintf(cleanup, sizeof(cleanup), "rm -rf %s", tmpl);
    (void)system(cleanup);
    unlink(socket_path);

    if (failures == 0) {
        printf("ok - warm restart\n");
        return 0;
    }
    return 1;
}
