#define _POSIX_C_SOURCE 200809L
#define _DARWIN_C_SOURCE /* sysconf(_SC_NPROCESSORS_ONLN) on macOS */
#define _DEFAULT_SOURCE  /* and on glibc */

/* Parse a whole tree on several threads. The walk records every file first;
 * workers then each parse with their own chunker (chunkers are not shared
 * across threads), and results stay in walk order so callers apply them
 * exactly as a single-threaded pass would. */
#include "parse_pool.h"

#include "pathutil.h"

#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* Below this many files, thread start-up costs more than it saves. */
#define PARSE_POOL_MIN_FILES 64
#define PARSE_POOL_MAX_THREADS 16

typedef struct {
    cberg_repo *repo;
    parse_set *set;
    atomic_size_t next;
    atomic_size_t done;
    atomic_int failed; /* first error stops every worker */
    cberg_status err;
    pthread_mutex_t err_mu;
} pool_ctx;

static int collect_cb(const char *abs, const char *rel, void *v) {
    parse_set *set = v;
    if (set->len == set->cap) {
        size_t cap = set->cap == 0 ? 1024 : set->cap * 2;
        parsed_file *grown = realloc(set->files, cap * sizeof(*grown));
        if (grown == NULL) {
            set->walk_err = CBERG_ERR_OUT_OF_MEMORY;
            return -1;
        }
        set->files = grown;
        set->cap = cap;
    }

    parsed_file *file = &set->files[set->len];
    memset(file, 0, sizeof(*file));
    file->abs = strdup(abs);
    file->rel = strdup(rel);
    set->len++;
    if (file->abs == NULL || file->rel == NULL) {
        set->walk_err = CBERG_ERR_OUT_OF_MEMORY;
        return -1;
    }
    return 0;
}

void parse_set_free(parse_set *set) {
    for (size_t i = 0; i < set->len; i++) {
        free(set->files[i].abs);
        free(set->files[i].rel);
        cberg_chunk_list_free(set->files[i].list);
        cberg_graph_fragment_free(set->files[i].frag);
    }
    free(set->files);
    memset(set, 0, sizeof(*set));
}

static void report_progress(pool_ctx *ctx) {
    size_t done = atomic_fetch_add(&ctx->done, 1) + 1;
    atomic_store(&ctx->repo->progress_completed, done);
    if (done % 1000 == 0) {
        fprintf(stderr, "cberg-index[%s]: scanned %zu files...\n", ctx->repo->key, done);
    }
}

static void record_failure(pool_ctx *ctx, cberg_status st) {
    pthread_mutex_lock(&ctx->err_mu);
    if (ctx->err == CBERG_OK) {
        ctx->err = st;
    }
    pthread_mutex_unlock(&ctx->err_mu);
    atomic_store(&ctx->failed, 1);
}

/* Parses files until none are left, using chunker (owned by this thread). */
static void parse_files(pool_ctx *ctx, cberg_chunker *chunker) {
    for (;;) {
        size_t i = atomic_fetch_add(&ctx->next, 1);
        if (i >= ctx->set->len || atomic_load(&ctx->failed)) {
            return;
        }

        parsed_file *file = &ctx->set->files[i];
        cberg_status st = repo_parse_file_with(ctx->repo, chunker, file->abs, file->rel, &file->list, &file->frag);
        if (st != CBERG_OK) {
            record_failure(ctx, st);
            return;
        }
        report_progress(ctx);
    }
}

static void *worker_main(void *v) {
    pool_ctx *ctx = v;
    cberg_chunker *chunker = NULL;
    cberg_status st = cberg_chunker_open(&chunker);
    if (st != CBERG_OK) {
        record_failure(ctx, st);
        return NULL;
    }

    parse_files(ctx, chunker);
    cberg_chunker_close(chunker);
    return NULL;
}

/* CBERG_PARSE_THREADS overrides; otherwise one per online core, capped. */
static size_t pool_threads(size_t files) {
    const char *forced = getenv("CBERG_PARSE_THREADS");
    long n = forced != NULL && forced[0] != '\0' ? strtol(forced, NULL, 10) : sysconf(_SC_NPROCESSORS_ONLN);
    if (n < 1 || files < PARSE_POOL_MIN_FILES) {
        n = 1;
    }
    if (n > PARSE_POOL_MAX_THREADS) {
        n = PARSE_POOL_MAX_THREADS;
    }
    return (size_t)n;
}

/* The calling thread parses alongside the workers with the engine's chunker. */
static void run_pool(pool_ctx *ctx, size_t threads) {
    pthread_t ids[PARSE_POOL_MAX_THREADS];
    size_t started = 0;
    for (size_t t = 1; t < threads; t++) {
        if (pthread_create(&ids[started], NULL, worker_main, ctx) == 0) {
            started++;
        }
    }

    parse_files(ctx, ctx->repo->eng->chunker);

    for (size_t t = 0; t < started; t++) {
        pthread_join(ids[t], NULL);
    }
}

cberg_status parse_tree(cberg_repo *r, parse_set *out) {
    memset(out, 0, sizeof(*out));
    if (cberg_fs_walk_files(r->root, &r->exclusions, collect_cb, out) != 0) {
        cberg_status st = out->walk_err != CBERG_OK ? out->walk_err : CBERG_ERR_IO;
        parse_set_free(out);
        return st;
    }

    pool_ctx ctx = {.repo = r, .set = out, .err = CBERG_OK};
    atomic_init(&ctx.next, 0);
    atomic_init(&ctx.done, 0);
    atomic_init(&ctx.failed, 0);
    pthread_mutex_init(&ctx.err_mu, NULL);

    run_pool(&ctx, pool_threads(out->len));
    pthread_mutex_destroy(&ctx.err_mu);

    if (ctx.err != CBERG_OK) {
        parse_set_free(out);
    }
    return ctx.err;
}
