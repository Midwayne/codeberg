#include "indexer_internal.h"

#include "../../src/graph/import_cache.h"

#include <stdio.h>
#include <string.h>

/* While queued vectors are still landing, the table and manifest on disk must
 * keep describing the last fully embedded state; they are saved afterwards. */
static int saves_deferred(const cberg_repo *r) {
    return atomic_load(&r->embedding);
}

void repo_progress_begin(cberg_repo *r, const char *phase, size_t total, size_t completed) {
    atomic_store(&r->progress_total, 0);
    atomic_store(&r->progress_completed, completed);
    atomic_store(&r->progress_phase, phase);
    atomic_store(&r->progress_total, total);
}

static int save_chunk_table(cberg_repo *r) {
    if (r->chunks_path == NULL) {
        return 1;
    }
    cberg_status st = cberg_chunk_table_save(r->table, r->chunks_path);
    if (st != CBERG_OK) {
        fprintf(stderr, "cberg-index[%s]: warning: could not persist chunk table: %s\n", r->key, cberg_status_str(st));
        return 0;
    }
    return 1;
}

void repo_save_manifest(cberg_repo *r) {
    if (r->manifest_path == NULL || r->manifest == NULL) {
        return;
    }
    if (saves_deferred(r)) {
        r->manifest_dirty = 1;
        return;
    }
    r->manifest_dirty = 0;
    cberg_status st = cberg_manifest_save(r->manifest, r->manifest_path);
    if (st != CBERG_OK) {
        fprintf(stderr, "cberg-index[%s]: warning: could not persist manifest: %s\n", r->key, cberg_status_str(st));
    }
}

static int save_graph(cberg_repo *r) {
    if (r->graph_path == NULL || r->graph == NULL) {
        return 1;
    }
    cberg_status st = cberg_graph_save(r->graph, r->graph_path);
    if (st != CBERG_OK) {
        fprintf(stderr, "cberg-index[%s]: warning: could not persist graph: %s\n", r->key, cberg_status_str(st));
        return 0;
    }
    return 1;
}

/* The table and graph stay dirty until both sidecars are written, so a failed
 * save is retried at shutdown. */
void repo_save_tables(cberg_repo *r) {
    if (saves_deferred(r)) {
        r->state_dirty = 1;
        return;
    }

    int table_saved = save_chunk_table(r);
    int graph_saved = save_graph(r);

    if (table_saved && graph_saved) {
        r->state_dirty = 0;
    }
}

void repo_save_state(cberg_repo *r) {
    repo_save_tables(r);
    repo_save_manifest(r);
}

/* Phase 2: rewrite IMPORTS that resolve via package manifests. Best-effort. */
void repo_resolve_imports(cberg_repo *r) {
    if (r->graph == NULL || r->root == NULL) {
        return;
    }
    r->state_dirty = 1;
    cberg_status st = cberg_graph_resolve_cached_ex(r->graph, r->root, &r->exclusions, &r->import_cache);
    if (st != CBERG_OK) {
        fprintf(stderr, "cberg-index[%s]: warning: import resolution failed: %s\n", r->key, cberg_status_str(st));
    }
}

/* True when next records anything prev does not: different content, or files
 * whose size or mtime moved and had to be hashed again. */
int repo_manifest_changed(const cberg_manifest *prev, const cberg_manifest *next) {
    if (prev == NULL || cberg_manifest_hashed_count(next) > 0) {
        return 1;
    }

    uint8_t a[CBERG_HASH_LEN];
    uint8_t b[CBERG_HASH_LEN];
    cberg_manifest_root(prev, a);
    cberg_manifest_root(next, b);
    return memcmp(a, b, CBERG_HASH_LEN) != 0;
}

/* Rebuild the manifest baseline from the current on-disk tree (stat-only for
 * unchanged files) so the next restart sees an accurate "what changed while we
 * were down". Failure is non-fatal: the baseline simply stays as it was.
 * Returns whether the baseline changed and needs saving. */
int repo_refresh_manifest(cberg_repo *r) {
    if (r->manifest_path == NULL) {
        return 0;
    }
    cberg_manifest *next = NULL;
    cberg_status st = cberg_manifest_rebuild_ex(r->manifest, r->root, &r->exclusions, &next);
    if (st != CBERG_OK) {
        fprintf(stderr, "cberg-index[%s]: warning: could not refresh manifest: %s\n", r->key, cberg_status_str(st));
        return 0;
    }

    int changed = repo_manifest_changed(r->manifest, next);
    cberg_manifest_free(r->manifest);
    r->manifest = next;
    return changed;
}

/* Health reports the last committed readiness while embedding is in flight. */
void repo_publish_status(cberg_repo *r) {
    atomic_store(&r->published_chunks, cberg_chunk_table_len(r->table));
    atomic_store(&r->published_ready, r->ready);
    if (r->ready) {
        repo_progress_begin(r, "complete", cberg_chunk_table_len(r->table), cberg_chunk_table_len(r->table));
    }
}
