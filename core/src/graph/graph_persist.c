/*
 * Snapshot format: magic + version guard, live node and ref counts, then the
 * records. Incompatible or truncated files load as NOT_FOUND (cold rebuild),
 * matching the chunk-table contract.
 *
 * Version 5 writes each distinct string once, in a table after the header,
 * and records name strings by table index (0 = NULL). Paths, modules, and
 * owners repeat across thousands of refs, so this is several times smaller
 * than version 4, which spelled every string inline. Version 4 still loads.
 */
#include "graph_store.h"

#include <stdlib.h>
#include <string.h>

#include "binio.h"
#include "graph_snapshot.h"

#define CBERG_GRAPH_MAGIC "CBG1"
/* v4 invalidates bindings extracted before lexical shadowing fixes. */
#define CBERG_GRAPH_VERSION_INLINE 4u
#define CBERG_GRAPH_VERSION 5u

/* A ref's kind, reverse flag, resolution, and binding share one u32. */
static uint32_t pack_ref_flags(const graph_ref_rec *rec) {
    return ((uint32_t)rec->binding << 24) | ((uint32_t)rec->resolution << 16) | ((uint32_t)rec->rev << 8) | rec->kind;
}

static void unpack_ref_flags(uint32_t packed, graph_ref_rec *rec) {
    rec->kind = (uint8_t)(packed & 0xFFu);
    rec->rev = (uint8_t)((packed >> 8) & 0x1u);
    rec->resolution = (uint8_t)((packed >> 16) & 0xFFu);
    rec->binding = (uint8_t)(packed >> 24);
}

/* ------------------------------------------------------------------ save */

/* Distinct record strings in first-use order. Graph strings are interned, so
 * one pointer stands for one spelling; keying by pointer skips hashing text. */
typedef struct {
    cberg_u64map *index; /* string pointer -> table index (1-based) */
    const char **strings;
    uint32_t count;
    uint32_t cap;
} string_table;

static void table_free(string_table *t) {
    cberg_u64map_free(t->index);
    free(t->strings);
}

static bool table_add(string_table *t, const char *s) {
    if (s == NULL || cberg_u64map_get(t->index, (uint64_t)(uintptr_t)s, NULL)) {
        return true;
    }

    if (t->count == t->cap) {
        uint32_t cap = t->cap == 0 ? 1024 : t->cap * 2;
        const char **grown = realloc(t->strings, cap * sizeof(*grown));
        if (grown == NULL) {
            return false;
        }
        t->strings = grown;
        t->cap = cap;
    }

    t->strings[t->count++] = s;
    return cberg_u64map_set(t->index, (uint64_t)(uintptr_t)s, t->count) == CBERG_OK;
}

static uint32_t table_ref(const string_table *t, const char *s) {
    uint64_t index = 0;
    return s != NULL && cberg_u64map_get(t->index, (uint64_t)(uintptr_t)s, &index) ? (uint32_t)index : 0;
}

static bool table_collect(string_table *t, const cberg_graph *graph) {
    t->index = cberg_u64map_new(4096);
    bool ok = t->index != NULL;

    for (size_t i = 0; ok && i < graph->nodes_len; i++) {
        const cberg_graph_node *node = &graph->nodes[i].pub;
        if (!graph->nodes[i].dead) {
            ok = table_add(t, node->name) && table_add(t, node->qname) && table_add(t, node->path);
        }
    }

    for (size_t i = 0; ok && i < graph->refs_len; i++) {
        const graph_ref_rec *rec = &graph->refs[i];
        if (!rec->dead) {
            ok = table_add(t, rec->name) && table_add(t, rec->path) && table_add(t, rec->module) && table_add(t, rec->owner);
        }
    }
    return ok;
}

static bool write_strings(FILE *f, const string_table *t) {
    bool ok = cberg_bin_w_u32(f, t->count) == CBERG_OK;
    for (uint32_t i = 0; ok && i < t->count; i++) {
        size_t length = strlen(t->strings[i]);
        ok = length < CBERG_BIN_STR_NULL && cberg_bin_w_u32(f, (uint32_t)length) == CBERG_OK &&
             cberg_bin_w_bytes(f, t->strings[i], length) == CBERG_OK;
    }
    return ok;
}

static bool write_node(FILE *f, const string_table *t, const cberg_graph_node *node) {
    return cberg_bin_w_u64(f, node->id) == CBERG_OK && cberg_bin_w_u32(f, (uint32_t)node->kind) == CBERG_OK &&
           cberg_bin_w_u32(f, (uint32_t)node->lang) == CBERG_OK && cberg_bin_w_u32(f, node->span.start_byte) == CBERG_OK &&
           cberg_bin_w_u32(f, node->span.end_byte) == CBERG_OK && cberg_bin_w_u32(f, node->span.start_line) == CBERG_OK &&
           cberg_bin_w_u32(f, node->span.end_line) == CBERG_OK && cberg_bin_w_u32(f, table_ref(t, node->name)) == CBERG_OK &&
           cberg_bin_w_u32(f, table_ref(t, node->qname)) == CBERG_OK && cberg_bin_w_u32(f, table_ref(t, node->path)) == CBERG_OK;
}

static bool write_ref(FILE *f, const string_table *t, const graph_ref_rec *rec) {
    return cberg_bin_w_u64(f, rec->src) == CBERG_OK && cberg_bin_w_u64(f, rec->dst) == CBERG_OK &&
           cberg_bin_w_u32(f, rec->line) == CBERG_OK && cberg_bin_w_u32(f, pack_ref_flags(rec)) == CBERG_OK &&
           cberg_bin_w_u32(f, table_ref(t, rec->name)) == CBERG_OK && cberg_bin_w_u32(f, table_ref(t, rec->path)) == CBERG_OK &&
           cberg_bin_w_u32(f, table_ref(t, rec->module)) == CBERG_OK && cberg_bin_w_u32(f, table_ref(t, rec->owner)) == CBERG_OK;
}

/* Writes the header, the string table, then every live node and ref. */
static bool write_snapshot(FILE *f, const cberg_graph *graph) {
    size_t live_nodes = 0;
    size_t live_refs = 0;
    cberg_graph_counts(graph, &live_nodes, &live_refs);

    string_table table = {0};
    bool ok = table_collect(&table, graph);

    ok = ok && cberg_bin_w_bytes(f, CBERG_GRAPH_MAGIC, 4) == CBERG_OK && cberg_bin_w_u32(f, CBERG_GRAPH_VERSION) == CBERG_OK &&
         cberg_bin_w_u64(f, live_nodes) == CBERG_OK && cberg_bin_w_u64(f, live_refs) == CBERG_OK && write_strings(f, &table);

    for (size_t i = 0; ok && i < graph->nodes_len; i++) {
        if (!graph->nodes[i].dead) {
            ok = write_node(f, &table, &graph->nodes[i].pub);
        }
    }

    for (size_t i = 0; ok && i < graph->refs_len; i++) {
        if (!graph->refs[i].dead) {
            ok = write_ref(f, &table, &graph->refs[i]);
        }
    }

    table_free(&table);
    return ok;
}

/* Writes to "<path>.tmp" and renames it into place, so a crash mid-save
 * leaves the previous snapshot intact. */
cberg_status cberg_graph_save(const cberg_graph *graph, const char *path) {
    if (graph == NULL || path == NULL) {
        return CBERG_ERR_INVALID_ARGUMENT;
    }

    char tmp[4096];
    int n = snprintf(tmp, sizeof tmp, "%s.tmp", path);
    if (n < 0 || (size_t)n >= sizeof tmp) {
        return CBERG_ERR_INVALID_ARGUMENT;
    }

    FILE *f = fopen(tmp, "wb");
    if (f == NULL) {
        return CBERG_ERR_IO;
    }
    setvbuf(f, NULL, _IOFBF, 1 << 20);

    bool ok = write_snapshot(f, graph) && fflush(f) == 0;
    ok = fclose(f) == 0 && ok;

    if (!ok || rename(tmp, path) != 0) {
        remove(tmp);
        return CBERG_ERR_IO;
    }
    return CBERG_OK;
}

/* ------------------------------------------------------------------ load */

static bool read_header(FILE *f, uint32_t *version, uint64_t *node_count, uint64_t *ref_count) {
    char magic[4];

    return cberg_bin_r_exact(f, magic, 4) == CBERG_OK && memcmp(magic, CBERG_GRAPH_MAGIC, 4) == 0 &&
           cberg_bin_r_u32(f, version) == CBERG_OK &&
           (*version == CBERG_GRAPH_VERSION || *version == CBERG_GRAPH_VERSION_INLINE) &&
           cberg_bin_r_u64(f, node_count) == CBERG_OK && cberg_bin_r_u64(f, ref_count) == CBERG_OK;
}

/* Reads one version 4 node record into g. A truncated or corrupt record is
 * NOT_FOUND, which makes the caller rebuild the graph cold. */
static cberg_status load_node(FILE *f, cberg_graph *g) {
    cberg_graph_node node = {0};
    uint32_t kind = 0;
    uint32_t lang = 0;
    char *name = NULL;
    char *qname = NULL;
    char *npath = NULL;

    bool ok = cberg_bin_r_u64(f, &node.id) == CBERG_OK && cberg_bin_r_u32(f, &kind) == CBERG_OK &&
              cberg_bin_r_u32(f, &lang) == CBERG_OK && cberg_bin_r_u32(f, &node.span.start_byte) == CBERG_OK &&
              cberg_bin_r_u32(f, &node.span.end_byte) == CBERG_OK && cberg_bin_r_u32(f, &node.span.start_line) == CBERG_OK &&
              cberg_bin_r_u32(f, &node.span.end_line) == CBERG_OK && cberg_bin_r_str(f, &name) == CBERG_OK &&
              cberg_bin_r_str(f, &qname) == CBERG_OK && cberg_bin_r_str(f, &npath) == CBERG_OK && name != NULL &&
              qname != NULL && kind <= CBERG_GNODE_MODULE;

    cberg_status st = CBERG_ERR_NOT_FOUND;
    if (ok) {
        node.kind = (cberg_graph_node_kind)kind;
        node.lang = (cberg_language)lang;
        node.name = name;
        node.qname = qname;
        node.path = npath;
        st = graph_add_node(g, &node);
    }

    free(name);
    free(qname);
    free(npath);
    return st;
}

/* Reads one version 4 ref record into g; corrupt records are NOT_FOUND like nodes. */
static cberg_status load_ref(FILE *f, cberg_graph *g) {
    graph_ref_rec rec = {0};
    uint32_t flags = 0;
    char *name = NULL;
    char *rpath = NULL;
    char *module = NULL;
    char *owner = NULL;

    bool ok = cberg_bin_r_u64(f, &rec.src) == CBERG_OK && cberg_bin_r_u64(f, &rec.dst) == CBERG_OK &&
              cberg_bin_r_u32(f, &rec.line) == CBERG_OK && cberg_bin_r_u32(f, &flags) == CBERG_OK &&
              cberg_bin_r_str(f, &name) == CBERG_OK && cberg_bin_r_str(f, &rpath) == CBERG_OK && rpath != NULL &&
              cberg_bin_r_str(f, &module) == CBERG_OK && cberg_bin_r_str(f, &owner) == CBERG_OK &&
              (flags >> 24) <= CBERG_BIND_UNKNOWN;

    cberg_status st = CBERG_ERR_NOT_FOUND;
    if (ok) {
        unpack_ref_flags(flags, &rec);
        rec.name = name;
        rec.path = rpath;
        rec.module = module;
        rec.owner = owner;
        st = graph_add_ref(g, &rec);
    }

    free(name);
    free(rpath);
    free(module);
    free(owner);
    return st;
}

static cberg_status load_inline_records(FILE *f, cberg_graph *g, uint64_t node_count, uint64_t ref_count) {
    cberg_status st = CBERG_OK;
    for (uint64_t i = 0; i < node_count && st == CBERG_OK; i++) {
        st = load_node(f, g);
    }
    for (uint64_t i = 0; i < ref_count && st == CBERG_OK; i++) {
        st = load_ref(f, g);
    }
    return st;
}

/* -------------------------------------------------- version 5 (in memory) */

/* Reads from the snapshot body in memory; any overrun clears ok. */
typedef struct {
    const unsigned char *at;
    const unsigned char *end;
    bool ok;
} cursor;

static void take(cursor *c, void *out, size_t n) {
    if (!c->ok || (size_t)(c->end - c->at) < n) {
        c->ok = false;
        memset(out, 0, n);
        return;
    }
    memcpy(out, c->at, n);
    c->at += n;
}

static uint32_t take_u32(cursor *c) {
    uint32_t v = 0;
    take(c, &v, sizeof v);
    return v;
}

static uint64_t take_u64(cursor *c) {
    uint64_t v = 0;
    take(c, &v, sizeof v);
    return v;
}

/* The string a table index names (0 = NULL); out-of-range clears ok. */
typedef struct {
    const char **strings; /* [0] = NULL, then the table */
    uint32_t count;
} loaded_table;

static const char *take_string(cursor *c, const loaded_table *t) {
    uint32_t index = take_u32(c);
    if (index > t->count) {
        c->ok = false;
        return NULL;
    }
    return t->strings[index];
}

static cberg_status read_table(cursor *c, cberg_graph *g, loaded_table *t) {
    t->count = take_u32(c);
    if (!c->ok || t->count > (size_t)(c->end - c->at) / sizeof(uint32_t)) {
        return CBERG_ERR_NOT_FOUND;
    }
    t->strings = calloc((size_t)t->count + 1, sizeof(*t->strings));
    if (t->strings == NULL) {
        return CBERG_ERR_OUT_OF_MEMORY;
    }

    for (uint32_t i = 1; i <= t->count; i++) {
        uint32_t length = take_u32(c);
        if (!c->ok || length > (size_t)(c->end - c->at)) {
            return CBERG_ERR_NOT_FOUND;
        }
        t->strings[i] = graph_intern_n(g, (const char *)c->at, length);
        if (t->strings[i] == NULL) {
            return CBERG_ERR_OUT_OF_MEMORY;
        }
        c->at += length;
    }
    return CBERG_OK;
}

static cberg_status read_node(cursor *c, const loaded_table *t, cberg_graph *g) {
    cberg_graph_node node = {0};
    node.id = take_u64(c);
    uint32_t kind = take_u32(c);
    node.lang = (cberg_language)take_u32(c);
    node.span.start_byte = take_u32(c);
    node.span.end_byte = take_u32(c);
    node.span.start_line = take_u32(c);
    node.span.end_line = take_u32(c);
    node.name = take_string(c, t);
    node.qname = take_string(c, t);
    node.path = take_string(c, t);

    if (!c->ok || node.name == NULL || node.qname == NULL || kind > CBERG_GNODE_MODULE) {
        return CBERG_ERR_NOT_FOUND;
    }
    node.kind = (cberg_graph_node_kind)kind;
    return graph_add_node(g, &node);
}

static cberg_status read_ref(cursor *c, const loaded_table *t, cberg_graph *g) {
    graph_ref_rec rec = {0};
    rec.src = take_u64(c);
    rec.dst = take_u64(c);
    rec.line = take_u32(c);
    uint32_t flags = take_u32(c);
    rec.name = take_string(c, t);
    rec.path = take_string(c, t);
    rec.module = take_string(c, t);
    rec.owner = take_string(c, t);

    if (!c->ok || rec.path == NULL || (flags >> 24) > CBERG_BIND_UNKNOWN) {
        return CBERG_ERR_NOT_FOUND;
    }
    unpack_ref_flags(flags, &rec);
    return graph_add_ref(g, &rec);
}

/* Reads the rest of f (the body after the header) into a heap buffer. */
static cberg_status read_body(FILE *f, unsigned char **out, size_t *out_len) {
    long start = ftell(f);
    if (start < 0 || fseek(f, 0, SEEK_END) != 0) {
        return CBERG_ERR_NOT_FOUND;
    }
    long end = ftell(f);
    if (end < start || fseek(f, start, SEEK_SET) != 0) {
        return CBERG_ERR_NOT_FOUND;
    }

    size_t length = (size_t)(end - start);
    unsigned char *body = malloc(length + 1);
    if (body == NULL) {
        return CBERG_ERR_OUT_OF_MEMORY;
    }
    if (fread(body, 1, length, f) != length) {
        free(body);
        return CBERG_ERR_NOT_FOUND;
    }

    *out = body;
    *out_len = length;
    return CBERG_OK;
}

static cberg_status load_table_records(FILE *f, cberg_graph *g, uint64_t node_count, uint64_t ref_count) {
    unsigned char *body = NULL;
    size_t length = 0;
    cberg_status st = read_body(f, &body, &length);
    if (st != CBERG_OK) {
        return st;
    }

    cursor c = {.at = body, .end = body + length, .ok = true};
    loaded_table table = {0};
    st = read_table(&c, g, &table);

    /* Record strings are already the graph's interned copies. */
    g->strings_interned = 1;
    for (uint64_t i = 0; i < node_count && st == CBERG_OK; i++) {
        st = read_node(&c, &table, g);
    }
    for (uint64_t i = 0; i < ref_count && st == CBERG_OK; i++) {
        st = read_ref(&c, &table, g);
    }
    g->strings_interned = 0;

    free(table.strings);
    free(body);
    return st;
}

cberg_status cberg_graph_load(const char *path, cberg_graph **out_graph) {
    if (path == NULL || out_graph == NULL) {
        return CBERG_ERR_INVALID_ARGUMENT;
    }
    *out_graph = NULL;

    FILE *f = fopen(path, "rb");
    if (f == NULL) {
        return CBERG_ERR_NOT_FOUND;
    }

    uint32_t version = 0;
    uint64_t node_count = 0;
    uint64_t ref_count = 0;
    if (!read_header(f, &version, &node_count, &ref_count)) {
        fclose(f);
        return CBERG_ERR_NOT_FOUND;
    }

    cberg_graph *g = NULL;
    cberg_status st = cberg_graph_new(&g);
    if (st == CBERG_OK) {
        st = version == CBERG_GRAPH_VERSION ? load_table_records(f, g, node_count, ref_count)
                                            : load_inline_records(f, g, node_count, ref_count);
    }
    fclose(f);

    if (st != CBERG_OK) {
        cberg_graph_free(g);
        return st;
    }

    g->snapshot_outdated = version != CBERG_GRAPH_VERSION;
    *out_graph = g;
    return CBERG_OK;
}

int cberg_graph_snapshot_outdated(const cberg_graph *graph) {
    return graph != NULL && graph->snapshot_outdated;
}
