#define _POSIX_C_SOURCE 200809L

#include "indexer_internal.h"

#include "parse_pool.h"
#include "pathutil.h"
#include "../../src/graph/graph_snapshot.h"

#include <stdio.h>
#include <stdlib.h>

/* ------------------------------------------------------------- cold start */

/* Capture the tree as the baseline the next restart diffs against. */
static void build_manifest(cberg_repo *r) {
    if (r->manifest_path == NULL) {
        return;
    }

    cberg_manifest *built = NULL;
    if (cberg_manifest_rebuild_ex(NULL, r->root, &r->exclusions, &built) != CBERG_OK) {
        fprintf(stderr, "cberg-index[%s]: warning: manifest build failed; restarts will re-scan all files\n", r->key);
        return;
    }

    cberg_manifest_free(r->manifest);
    r->manifest = built;
}

/* Walk every file, chunk it, and capture a manifest baseline for next time.
 * Used both on a true cold start (empty table) and as the fallback when a
 * chunk table was restored but no manifest was: in the latter case unchanged
 * chunks still keep their ids, so sync re-embeds nothing. */
static cberg_status walk_and_sync(cberg_repo *r) {
    parse_set parsed;
    cberg_status st = parse_tree(r, &parsed);
    if (st != CBERG_OK) {
        return st;
    }

    /* Batch in walk order, so chunk ids match a single-threaded pass. */
    chunk_batch batch;
    chunk_batch_init(&batch);
    for (size_t i = 0; st == CBERG_OK && i < parsed.len; i++) {
        st = chunk_batch_add_file(&batch, parsed.files[i].list, parsed.files[i].frag);
        parsed.files[i].list = NULL;
        parsed.files[i].frag = NULL;
    }
    parse_set_free(&parsed);
    if (st == CBERG_OK) {
        st = repo_sync_table(r, &batch);
    }
    chunk_batch_reset(&batch);
    if (st != CBERG_OK) {
        return st;
    }

    build_manifest(r);
    repo_resolve_imports(r);
    return CBERG_OK;
}

/* ---------------------------------------------------------- graph rebuild */

/* Applies one re-parsed file's graph fragment; its chunks stay as they are. */
static void apply_rebuilt_fragment(cberg_repo *r, const parsed_file *file) {
    if (file->frag == NULL) {
        return;
    }

    r->state_dirty = 1;
    cberg_status st = cberg_graph_apply(r->graph, file->frag, repo_graph_key_resolver, r->table);
    if (st != CBERG_OK) {
        fprintf(stderr, "cberg-index[%s]: warning: graph rebuild failed for '%s': %s\n", r->key, file->rel, cberg_status_str(st));
    }
}

/* Full graph re-extraction from source. Used when the chunk table restored
 * warm but the .graph sidecar is missing or incompatible: chunks and vectors
 * stay warm, only the structural pass re-runs (no ONNX involved). The chunk
 * table must already be synced. */
static void rebuild_graph(cberg_repo *r) {
    if (r->graph == NULL) {
        return;
    }

    fprintf(stderr, "cberg-index[%s]: graph sidecar missing or stale; re-extracting\n", r->key);
    repo_progress_begin(r, "graph", 0, 0);

    parse_set parsed;
    cberg_status why = parse_tree(r, &parsed);
    if (why != CBERG_OK) {
        fprintf(stderr, "cberg-index[%s]: warning: graph rebuild walk failed (%s); graph is partial\n", r->key, cberg_status_str(why));
    }

    for (size_t i = 0; why == CBERG_OK && i < parsed.len; i++) {
        apply_rebuilt_fragment(r, &parsed.files[i]);
    }
    if (why == CBERG_OK) {
        parse_set_free(&parsed);
    }
    repo_resolve_imports(r);
}

/* ------------------------------------------------------------- warm start */

/* Swap in the graph sidecar. Returns 0 when the repo keeps a graph on disk
 * but the snapshot is missing or incompatible. */
static int restore_graph(cberg_repo *r) {
    if (r->graph == NULL || r->graph_path == NULL) {
        return 1;
    }

    cberg_graph *loaded = NULL;
    if (cberg_graph_load(r->graph_path, &loaded) != CBERG_OK) {
        return 0;
    }

    cberg_graph_free(r->graph);
    r->graph = loaded;

    /* An older snapshot format still loads; save it again in the current one. */
    if (cberg_graph_snapshot_outdated(loaded)) {
        r->state_dirty = 1;
    }
    return 1;
}

static cberg_manifest *load_manifest(const cberg_repo *r) {
    cberg_manifest *saved = NULL;
    if (r->manifest_path == NULL || cberg_manifest_load(r->manifest_path, &saved) != CBERG_OK) {
        return NULL;
    }
    return saved;
}

/* Re-chunk what the diff added or modified and drop what it deleted. The
 * diff's paths borrow from the manifests it compared; both must outlive
 * this call. An empty diff leaves the restored state exactly as it was. */
static cberg_status apply_manifest_diff(cberg_repo *r, const cberg_manifest_changes *diff) {
    size_t rechunk_n = diff->added_len + diff->modified_len;
    char **rechunk = NULL;

    if (rechunk_n == 0 && diff->deleted_len == 0) {
        fprintf(stderr, "cberg-index[%s]: warm restart: no changes since last run\n", r->key);
        return CBERG_OK;
    }

    if (rechunk_n > 0) {
        rechunk = malloc(rechunk_n * sizeof(*rechunk));
        if (rechunk == NULL) {
            return CBERG_ERR_OUT_OF_MEMORY;
        }

        size_t n = 0;
        for (size_t i = 0; i < diff->added_len; i++) {
            rechunk[n++] = (char *)diff->added[i];
        }
        for (size_t i = 0; i < diff->modified_len; i++) {
            rechunk[n++] = (char *)diff->modified[i];
        }
    }

    cberg_status st = repo_apply_path_changes(r, rechunk, rechunk_n, (char **)diff->deleted, diff->deleted_len);
    free(rechunk);

    if (st == CBERG_OK) {
        fprintf(stderr, "cberg-index[%s]: warm restart: %zu added, %zu modified, %zu deleted since last run\n", r->key, diff->added_len, diff->modified_len, diff->deleted_len);
    }
    return st;
}

/* Diff the saved tree against a fresh rebuild (stat-only for unchanged
 * files) and re-chunk only what changed. On success *out_current is the
 * fresh tree, owned by the caller, and *out_changed says whether any file
 * was added, modified, or deleted. */
static cberg_status sync_since(cberg_repo *r, const cberg_manifest *saved, cberg_manifest **out_current, int *out_changed) {
    cberg_manifest *current = NULL;
    cberg_status st = cberg_manifest_rebuild_ex(saved, r->root, &r->exclusions, &current);
    if (st != CBERG_OK) {
        return st;
    }

    cberg_manifest_changes diff = {0};
    st = cberg_manifest_diff(saved, current, &diff);
    if (st == CBERG_OK) {
        *out_changed = diff.added_len + diff.modified_len + diff.deleted_len > 0;
        st = apply_manifest_diff(r, &diff);
        cberg_manifest_diff_free(&diff);
    }

    if (st != CBERG_OK) {
        cberg_manifest_free(current);
        return st;
    }

    *out_current = current;
    return CBERG_OK;
}

/* Bring a restored table and graph up to date with the tree on disk. Takes
 * ownership of saved. */
static cberg_status sync_restored(cberg_repo *r, cberg_manifest *saved, int graph_restored) {
    cberg_manifest *current = NULL;
    int changed = 0;
    cberg_status st = sync_since(r, saved, &current, &changed);
    if (st != CBERG_OK) {
        cberg_manifest_free(saved);
        return st;
    }

    int baseline_moved = repo_manifest_changed(saved, current);
    cberg_manifest_free(saved);
    cberg_manifest_free(r->manifest);
    r->manifest = current; /* the fresh tree becomes the new baseline */

    /* Nothing changed: the restored graph already holds every resolved import,
     * and the sidecars on disk are current. The import cache builds lazily on
     * the first later change. */
    if (!changed && graph_restored) {
        if (baseline_moved) {
            repo_save_manifest(r);
        }
        if (r->state_dirty) {
            repo_save_tables(r);
        }
        return CBERG_OK;
    }

    if (graph_restored) {
        repo_resolve_imports(r);
    } else {
        rebuild_graph(r); /* the diff only re-parsed changed files; cover the rest */
    }

    repo_save_state(r);
    return CBERG_OK;
}

/* Reuse the persisted chunk table so unchanged chunks keep their ids (and
 * embeddings). CBERG_ERR_NOT_FOUND means there is no prior state. */
static cberg_status bootstrap_warm(cberg_repo *r) {
    cberg_chunk_table *restored = NULL;
    cberg_status st = cberg_chunk_table_load(r->chunks_path, &restored);
    if (st != CBERG_OK) {
        return st;
    }
    cberg_chunk_table_free(r->table);
    r->table = restored;

    int graph_restored = restore_graph(r);

    /* Chunk table but no manifest baseline: we still avoid re-embedding (ids
     * were restored), but must walk + re-chunk every file to learn what
     * changed. Re-parsing every file rebuilds the graph as a side effect. */
    cberg_manifest *saved = load_manifest(r);
    if (saved == NULL) {
        st = walk_and_sync(r);
        if (st == CBERG_OK) {
            repo_save_state(r);
        }
        return st;
    }

    return sync_restored(r, saved, graph_restored);
}

/* Warm when prior state is on disk, cold otherwise. */
static cberg_status bootstrap_locked(cberg_repo *r) {
    if (r->chunks_path != NULL) {
        cberg_status st = bootstrap_warm(r);
        if (st != CBERG_ERR_NOT_FOUND) {
            return st;
        }
    }

    cberg_status st = walk_and_sync(r);
    if (st == CBERG_OK) {
        repo_save_state(r);
    }
    return st;
}

cberg_status cberg_repo_bootstrap(cberg_repo *r) {
    pthread_mutex_lock(&r->mu);
    atomic_store(&r->progress_active, 1);
    repo_progress_begin(r, "counting", 0, 0);

    /* Vectors are queued for the watch loop so the repo opens for text and
     * graph queries as soon as its chunks and graph are built. */
    r->defer_vectors = 1;
    cberg_status st = bootstrap_locked(r);
    r->defer_vectors = 0;
    if (st == CBERG_OK) {
        r->ready = 1;
    }

    repo_publish_status(r);
    atomic_store(&r->progress_active, 0);
    pthread_mutex_unlock(&r->mu);
    return st;
}
