#ifndef CBERG_GRAPH_SNAPSHOT_H
#define CBERG_GRAPH_SNAPSHOT_H

#include "codeberg/codeberg.h"

/* Private to the indexer: nonzero when graph was loaded from a snapshot in an
 * older on-disk format that still loads but should be saved again. */
int cberg_graph_snapshot_outdated(const cberg_graph *graph);

#endif
