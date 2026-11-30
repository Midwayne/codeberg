#define _POSIX_C_SOURCE 200809L

#include "indexer_internal.h"

#include "../../src/graph/import_cache.h"
#include "chunk_table_internal.h"
#include "fileio.h"

#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

cberg_status repo_graph_key_resolver(void *ctx, const char *key, uint64_t *out_id) {
    const cberg_stored_chunk *sc = cberg_chunk_table_find_by_key(ctx, key);
    if (sc == NULL) {
        return CBERG_ERR_NOT_FOUND;
    }
    *out_id = sc->id;
    return CBERG_OK;
}

/* Patch the graph with the batch's fragments. Runs right after the chunk-table
 * sync so fragment defs resolve to fresh chunk ids; failures degrade the graph
 * (a file's structure goes missing until its next change) but never fail the
 * chunk/vector pipeline. Caller holds r->mu. */
static void apply_graph_fragments(cberg_repo *r, chunk_batch *batch) {
    if (r->graph == NULL) {
        return;
    }
    repo_progress_begin(r, "graph", batch->frags_len, 0);
    for (size_t i = 0; i < batch->frags_len; i++) {
        cberg_status st = cberg_graph_apply(r->graph, batch->frags[i], repo_graph_key_resolver, r->table);
        if (st != CBERG_OK) {
            fprintf(stderr, "cberg-index[%s]: warning: graph update failed for '%s': %s\n", r->key, cberg_graph_fragment_path(batch->frags[i]), cberg_status_str(st));
        }
        atomic_store(&r->progress_completed, i + 1);
    }
}

/* Commit chunk table + graph fragments. On success the dual-index text side is
 * consistent; callers that also drop graph paths (deletes / empty rechunks)
 * should do so before repo_sync_vectors so a later vector failure cannot leave
 * stale graph nodes for paths already removed from the table. */
cberg_status repo_sync_chunks(cberg_repo *r, chunk_batch *batch, cberg_changes *out_ch) {
    cberg_changes ch = {0};
    cberg_status st = cberg_chunk_table_sync(r->table, batch->items, batch->len, &ch);
    if (st != CBERG_OK) {
        return st;
    }
    r->state_dirty = 1;
    apply_graph_fragments(r, batch);
    atomic_store(&r->published_chunks, cberg_chunk_table_len(r->table));
    if (out_ch != NULL) {
        *out_ch = ch;
    }
    return CBERG_OK;
}

cberg_status repo_sync_table(cberg_repo *r, chunk_batch *batch) {
    cberg_changes ch = {0};
    cberg_status st = repo_sync_chunks(r, batch, &ch);
    if (st != CBERG_OK) {
        return st;
    }

    /* The table and graph hold their own copies now; free the per-file lists
     * and fragments before embedding instead of carrying them through it. */
    chunk_batch_reset(batch);
    return repo_sync_vectors(r, &ch);
}

/* One bad file must not cost the project its index: say which file was left
 * out and why, then carry on. Capped so a tree of them cannot flood the log. */
static void warn_skipped(cberg_repo *r, const char *rel, const char *reason) {
    static atomic_size_t skipped;
    size_t n = atomic_fetch_add(&skipped, 1) + 1;

    if (n <= 20 || n % 1000 == 0) {
        fprintf(stderr, "cberg-index[%s]: warning: skipped '%s': %s (%zu skipped so far)\n", r->key, rel, reason, n);
    }
}

/* Chunk (and, when the repo has a graph, extract) one file. out_frag may be
 * NULL to skip extraction; a NULL *out_frag with OK means the file carries no
 * graph structure (markdown, config, unknown language, or unreadable).
 *
 * Only running out of memory is an error. A file that cannot be read or
 * parsed is skipped with a warning and reported like an empty one. */
/* Reads a source file into *out_data. Oversized, vanished, or unreadable
 * files leave *out_data NULL and are skipped (with a warning unless the file
 * simply vanished); only running out of memory is an error. */
static cberg_status read_source(cberg_repo *r, const char *abs, const char *rel, char **out_data, size_t *out_len) {
    *out_data = NULL;

    /* Generated parsers, bundles and data dumps dwarf hand-written code and
     * would dominate both indexing time and search results. */
    struct stat info;
    uint64_t limit = r->eng->max_file_bytes;
    if (limit > 0 && stat(abs, &info) == 0 && (uint64_t)info.st_size > limit) {
        warn_skipped(r, rel, "larger than CBERG_MAX_FILE_BYTES");
        return CBERG_OK;
    }

    errno = 0;
    *out_data = cberg_read_file(abs, out_len);
    if (*out_data != NULL) {
        return CBERG_OK;
    }
    if (errno == ENOMEM) {
        return CBERG_ERR_OUT_OF_MEMORY;
    }
    if (errno != ENOENT) {
        warn_skipped(r, rel, errno != 0 ? strerror(errno) : "unreadable");
    }
    return CBERG_OK;
}

cberg_status repo_parse_file(cberg_repo *r, const char *abs, const char *rel, cberg_chunk_list **out, cberg_graph_fragment **out_frag) {
    return repo_parse_file_with(r, r->eng->chunker, abs, rel, out, out_frag);
}

cberg_status repo_parse_file_with(cberg_repo *r, cberg_chunker *chunker, const char *abs, const char *rel, cberg_chunk_list **out, cberg_graph_fragment **out_frag) {
    *out = NULL;
    if (out_frag != NULL) {
        *out_frag = NULL;
    }

    /* Decide by name first: binaries and assets are never read into memory. */
    cberg_language lang = cberg_language_from_path(rel);
    if (lang == CBERG_LANG_UNKNOWN) {
        return CBERG_OK;
    }

    char *data = NULL;
    size_t len = 0;
    cberg_status st = read_source(r, abs, rel, &data, &len);
    if (data == NULL) {
        return st;
    }

    cberg_chunk_list *list = NULL;
    st = cberg_chunker_analyze(chunker, lang, rel, data, len, &list, r->graph != NULL ? out_frag : NULL);
    if (st == CBERG_OK && list != NULL) {
        st = cberg_chunk_list_hash_bodies(list, data, len);
    }
    free(data);

    if (st == CBERG_OK) {
        *out = list;
        return CBERG_OK;
    }

    /* A file that fails to parse is skipped like an empty one. */
    if (out_frag != NULL) {
        cberg_graph_fragment_free(*out_frag);
        *out_frag = NULL;
    }
    cberg_chunk_list_free(list);
    if (st != CBERG_ERR_OUT_OF_MEMORY) {
        warn_skipped(r, rel, cberg_status_str(st));
        st = CBERG_OK;
    }
    return st;
}

/* Re-chunk each path into the batch. Paths that no longer yield chunks are
 * appended to `emptied`, which must have room for all of them. */
static cberg_status rechunk_paths(cberg_repo *r, chunk_batch *batch, char **paths, size_t paths_n, char **emptied, size_t *emptied_n) {
    for (size_t i = 0; i < paths_n; i++) {
        char abs[4096];
        snprintf(abs, sizeof(abs), "%s/%s", r->root, paths[i]);

        cberg_chunk_list *list = NULL;
        cberg_graph_fragment *frag = NULL;
        cberg_status st = repo_parse_file(r, abs, paths[i], &list, &frag);
        if (st != CBERG_OK) {
            return st;
        }

        if (list == NULL) {
            emptied[(*emptied_n)++] = paths[i];
        }

        st = chunk_batch_add_file(batch, list, frag);
        if (st != CBERG_OK) {
            return st;
        }
    }
    return CBERG_OK;
}

static void drop_graph_files(cberg_repo *r, char **paths, size_t paths_n) {
    if (r->graph == NULL) {
        return;
    }

    for (size_t i = 0; i < paths_n; i++) {
        cberg_graph_remove_file(r->graph, paths[i]);
        r->state_dirty = 1;
    }
}

static void note_import_changes(cberg_repo *r, char **rechunk, size_t rechunk_n, char **deleted, size_t deleted_n) {
    for (size_t i = 0; i < rechunk_n; i++) {
        cberg_import_cache_note(&r->import_cache, rechunk[i], 0);
    }
    for (size_t i = 0; i < deleted_n; i++) {
        cberg_import_cache_note(&r->import_cache, deleted[i], 1);
    }
}

/* Carry over every chunk except those of `rechunk`+`deleted`, re-chunk
 * `rechunk` from disk, and sync the union — so only the affected files are
 * parsed and only chunks whose content moved get re-embedded.
 *
 * Graph drops for deleted / emptied paths run after repo_sync_chunks (table +
 * fragment apply) and before repo_sync_vectors, so a vector failure cannot
 * leave stale graph nodes for paths already removed from the chunk table, and
 * a failed parse or chunk sync cannot drop graph state ahead of the table. */
/* Fills batch with every unchanged chunk plus the re-chunked files, and
 * lists in graph_drop the paths that lose their graph nodes: deleted files
 * and files that no longer yield chunks. graph_drop borrows the caller's
 * strings and needs room for rechunk_n + deleted_n entries. */
static cberg_status build_changed_batch(cberg_repo *r, chunk_batch *batch, char **rechunk, size_t rechunk_n, char **deleted, size_t deleted_n, char **graph_drop, size_t *graph_drop_n) {
    char **replaced = calloc(rechunk_n + deleted_n + 1, sizeof(*replaced));
    if (replaced == NULL) {
        return CBERG_ERR_OUT_OF_MEMORY;
    }

    size_t replaced_n = 0;
    for (size_t i = 0; i < deleted_n; i++) {
        replaced[replaced_n++] = deleted[i];
    }
    for (size_t i = 0; i < rechunk_n; i++) {
        replaced[replaced_n++] = rechunk[i];
    }

    cberg_status st = chunk_batch_add_table_except(r, batch, replaced, replaced_n);
    free(replaced);
    if (st == CBERG_OK) {
        st = rechunk_paths(r, batch, rechunk, rechunk_n, graph_drop, graph_drop_n);
    }

    for (size_t i = 0; st == CBERG_OK && i < deleted_n; i++) {
        graph_drop[(*graph_drop_n)++] = deleted[i];
    }
    return st;
}

cberg_status repo_apply_path_changes(cberg_repo *r, char **rechunk, size_t rechunk_n, char **deleted, size_t deleted_n) {
    note_import_changes(r, rechunk, rechunk_n, deleted, deleted_n);

    char **graph_drop = calloc(rechunk_n + deleted_n + 1, sizeof(*graph_drop));
    if (graph_drop == NULL) {
        return CBERG_ERR_OUT_OF_MEMORY;
    }

    chunk_batch batch;
    chunk_batch_init(&batch);

    size_t graph_drop_n = 0;
    cberg_changes ch = {0};
    cberg_status st = build_changed_batch(r, &batch, rechunk, rechunk_n, deleted, deleted_n, graph_drop, &graph_drop_n);
    if (st == CBERG_OK) {
        st = repo_sync_chunks(r, &batch, &ch);
    }

    if (st == CBERG_OK) {
        drop_graph_files(r, graph_drop, graph_drop_n);
        chunk_batch_reset(&batch);
        st = repo_sync_vectors(r, &ch);
    }

    chunk_batch_reset(&batch);
    free(graph_drop);
    return st;
}
