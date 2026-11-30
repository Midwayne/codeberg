#define _POSIX_C_SOURCE 200809L

/* Vectors a bootstrap queued instead of embedding inline. The watch loop
 * drains them a window at a time, holding the repository lock only to add
 * each vector, so text and graph queries run while embedding continues and
 * file edits are still picked up between windows. The chunk table and
 * manifest are saved only once every queued vector has landed, so a restart
 * mid-way recovers exactly as an interrupted bootstrap would. */
#include "indexer_internal.h"

#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Chunks embedded per step. Shutdown and file edits wait for the current
 * step, so it stays a few seconds of CPU inference; the queue is sorted by
 * body hash, so duplicates still share a step and are embedded once. */
#define PENDING_WINDOW 128

typedef struct {
    uint64_t id;
    uint32_t length;
    uint8_t hash[CBERG_HASH_LEN];
} pending_key;

static int compare_pending(const void *a, const void *b) {
    const pending_key *x = a;
    const pending_key *y = b;
    if (x->length != y->length) {
        return x->length < y->length ? -1 : 1;
    }

    int c = memcmp(x->hash, y->hash, CBERG_HASH_LEN);
    return c != 0 ? c : (x->id > y->id) - (x->id < y->id);
}

/* Orders the queue shortest body first, as one inline pass sorts its window,
 * so each embed call pads little. Identical bodies have equal lengths and
 * hashes, so they end up adjacent and next_rows keeps them in one step. */
static void sort_pending(cberg_repo *r) {
    pending_key *keys = malloc((r->pending_len + 1) * sizeof(*keys));
    if (keys == NULL) {
        return; /* unsorted still embeds correctly, with less reuse */
    }

    for (size_t i = 0; i < r->pending_len; i++) {
        const cberg_stored_chunk *sc = cberg_chunk_table_find_by_id(r->table, r->pending_ids[i]);
        keys[i].id = r->pending_ids[i];
        keys[i].length = 0;
        memset(keys[i].hash, 0, CBERG_HASH_LEN);
        if (sc != NULL) {
            keys[i].length = sc->chunk.span.end_byte - sc->chunk.span.start_byte;
            memcpy(keys[i].hash, sc->chunk.content_hash, CBERG_HASH_LEN);
        }
    }

    qsort(keys, r->pending_len, sizeof(*keys), compare_pending);
    for (size_t i = 0; i < r->pending_len; i++) {
        r->pending_ids[i] = keys[i].id;
    }
    free(keys);
}

static void begin_pending(cberg_repo *r) {
    sort_pending(r);
    r->pending_done = 0;
    atomic_store(&r->progress_active, 1);
    repo_progress_begin(r, "embedding", r->pending_len, 0);
    fprintf(stderr, "cberg-index[%s]: embedding %zu chunks; text and graph search are ready\n", r->key, r->pending_len);
}

static void clear_pending(cberg_repo *r) {
    free(r->pending_ids);
    r->pending_ids = NULL;
    r->pending_len = 0;
    r->pending_next = 0;
    atomic_store(&r->embedding, 0);
}

/* Saves the index, then the sidecars whose saves waited on it. */
static void finish_pending(cberg_repo *r) {
    size_t total = r->pending_len;

    pthread_mutex_lock(&r->mu);
    cberg_status st = cberg_index_save(r->index);
    clear_pending(r);
    if (st == CBERG_OK) {
        if (r->state_dirty) {
            repo_save_tables(r);
        }
        if (r->manifest_dirty) {
            repo_save_manifest(r);
        }
    } else {
        fprintf(stderr, "cberg-index[%s]: warning: could not save vector index: %s\n", r->key, cberg_status_str(st));
    }
    atomic_store(&r->progress_active, 0);
    repo_publish_status(r);
    pthread_mutex_unlock(&r->mu);

    fprintf(stderr, "cberg-index[%s]: embedding complete: %zu chunks\n", r->key, total);
}

static int same_body(const cberg_stored_chunk *a, const cberg_stored_chunk *b) {
    return memcmp(a->chunk.content_hash, b->chunk.content_hash, CBERG_HASH_LEN) == 0;
}

/* The next step's chunks still in the table (deleted ones are skipped). A
 * full step runs on past its size while the next chunk repeats the last
 * body, so duplicates are never split across steps. rows holds cap entries
 * and grows as needed. */
static size_t next_rows(cberg_repo *r, const cberg_stored_chunk ***rows, size_t *cap) {
    size_t n = 0;
    while (r->pending_next < r->pending_len) {
        const cberg_stored_chunk *sc = cberg_chunk_table_find_by_id(r->table, r->pending_ids[r->pending_next]);
        if (sc != NULL && n >= PENDING_WINDOW && !same_body(sc, (*rows)[n - 1])) {
            break;
        }
        r->pending_next++;
        if (sc == NULL) {
            continue;
        }

        if (n == *cap) {
            const cberg_stored_chunk **grown = realloc(*rows, *cap * 2 * sizeof(**rows));
            if (grown == NULL) {
                break; /* the rest of the run lands next step */
            }
            *rows = grown;
            *cap *= 2;
        }
        (*rows)[n++] = sc;
    }
    return n;
}

/* A failed window falls back to rebuilding the whole index, as a failed
 * inline sync does; if that fails too the repo stops answering. */
static cberg_status recover(cberg_repo *r, cberg_status why) {
    fprintf(stderr, "cberg-index[%s]: embedding failed (%s); rebuilding index\n", r->key, cberg_status_str(why));

    pthread_mutex_lock(&r->mu);
    cberg_status st = repo_rebuild_vectors(r);
    if (st != CBERG_OK) {
        r->ready = 0;
    }
    repo_publish_status(r);
    pthread_mutex_unlock(&r->mu);

    if (st == CBERG_OK) {
        r->pending_next = r->pending_len;
        finish_pending(r);
    }
    return st;
}

cberg_status repo_embed_pending_step(cberg_repo *r) {
    if (!atomic_load(&r->embedding)) {
        return CBERG_OK;
    }
    if (r->pending_next == 0 && r->pending_done == 0) {
        begin_pending(r);
    }

    size_t cap = PENDING_WINDOW;
    const cberg_stored_chunk **rows = malloc(cap * sizeof(*rows));
    if (rows == NULL) {
        return CBERG_ERR_OUT_OF_MEMORY;
    }
    size_t n = next_rows(r, &rows, &cap);

    /* The main thread is the only writer, so it reads the table unlocked. */
    cberg_status st = n > 0 ? repo_embed_rows_unlocked(r, rows, n, r->pending_len) : CBERG_OK;
    free(rows);
    if (st != CBERG_OK) {
        return recover(r, st);
    }

    if (r->pending_next >= r->pending_len) {
        finish_pending(r);
    }
    return CBERG_OK;
}

int cberg_engine_embedding(const cberg_engine *eng) {
    for (size_t i = 0; i < eng->repos_len; i++) {
        if (atomic_load(&eng->repos[i]->embedding)) {
            return 1;
        }
    }
    return 0;
}
