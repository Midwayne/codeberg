/** Files the demo answer cites, served in place of `/api/source` so citations open without a daemon. */

const split = `/* Boundary selection for semantic chunks. */
#include "chunk_internal.h"

#include <string.h>

static size_t node_bytes(TSNode node) {
  return ts_node_end_byte(node) - ts_node_start_byte(node);
}

static int emit_chunk(cberg_chunker *c, TSNode node) {
  cberg_chunk chunk = {
    .start_byte = ts_node_start_byte(node),
    .end_byte = ts_node_end_byte(node),
    .start_line = ts_node_start_point(node).row + 1,
    .end_line = ts_node_end_point(node).row + 1,
  };

  return chunk_list_push(&c->chunks, &chunk);
}

static int split_children(cberg_chunker *c, TSNode node, int depth);

/*
 * A node that fits becomes one chunk. Larger nodes recurse into their
 * children, so functions split at statement blocks rather than mid-line.
 */
int split_node(cberg_chunker *c, TSNode node, int depth) {
  if (depth > c->opts.max_depth) {
    return emit_line_windows(c, node);
  }

  if (node_bytes(node) <= c->opts.max_chunk_bytes) {
    return emit_chunk(c, node);
  }

  return split_children(c, node, depth + 1);
}

static int split_children(cberg_chunker *c, TSNode node, int depth) {
  uint32_t count = ts_node_named_child_count(node);

  for (uint32_t i = 0; i < count; i++) {
    TSNode child = ts_node_named_child(node, i);

    if (merge_small_sibling(c, child)) {
      continue;
    }

    int rc = split_node(c, child, depth);
    if (rc != 0) {
      return rc;
    }
  }

  return flush_pending_merge(c);
}
`;

const header = `#ifndef CODEBERG_H
#define CODEBERG_H

#include <stddef.h>
#include <stdint.h>

/* Chunker options. Zero values select the defaults. */
typedef struct cberg_chunk_opts {
  size_t max_chunk_bytes; /* default 2048 */
  size_t min_chunk_bytes; /* default 64; smaller siblings merge */
  int max_depth;          /* default 12; deeper nodes use line windows */
} cberg_chunk_opts;

#endif
`;

const files: Record<string, string> = {
  'core/src/chunk/split.c': split,
  'core/include/codeberg/codeberg.h': header,
};

export function sourceDemoResponse(url: URL): Response | undefined {
  if (url.pathname !== '/api/source') return;

  const path = url.searchParams.get('path') ?? '';
  const content = files[path];
  if (content == null) return new Response(`${path} was not found in this project.`, { status: 404 });

  return Response.json({ repo: 'codeberg', path, content, startLine: 1, totalLines: content.split('\n').length });
}
