#ifndef CBERG_INDEX_PARSE_POOL_H
#define CBERG_INDEX_PARSE_POOL_H

#include "indexer_internal.h"

/* One walked file and what parsing it produced (both NULL when it yields no
 * chunks). The set owns every string, list, and fragment until a caller takes
 * one by setting the field to NULL. */
typedef struct {
    char *abs;
    char *rel;
    cberg_chunk_list *list;
    cberg_graph_fragment *frag;
} parsed_file;

typedef struct {
    parsed_file *files; /* walk order */
    size_t len;
    size_t cap;
    cberg_status walk_err;
} parse_set;

/* Walks r->root and parses every file on a pool of threads (one chunker
 * each). Files keep walk order so applying them matches a sequential pass.
 * Unreadable files are skipped as in repo_parse_file; only running out of
 * memory or a failed walk is an error, and then *out is left empty. */
cberg_status parse_tree(cberg_repo *r, parse_set *out);
void parse_set_free(parse_set *set);

#endif
