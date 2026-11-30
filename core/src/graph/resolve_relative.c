#include <stdbool.h>
#include <stdio.h>
#include <string.h>

#include "graph_internal.h"

/* Normalize against the importing file, rejecting paths outside the repository. */
static int relative_path(const char *source, const char *import, char *out, size_t capacity) {
    const char *slash = strrchr(source, '/');
    size_t directory = slash != NULL ? (size_t)(slash - source + 1) : 0;
    char combined[4096];
    int length = snprintf(combined, sizeof combined, "%.*s%s", (int)directory, source, import);
    if (length < 0 || (size_t)length >= sizeof combined)
        return 0;

    size_t used = 0;
    char *state = NULL;
    for (char *part = strtok_r(combined, "/\\", &state); part != NULL; part = strtok_r(NULL, "/\\", &state)) {
        if (strcmp(part, ".") == 0)
            continue;
        if (strcmp(part, "..") == 0) {
            if (used == 0)
                return 0;
            while (used > 0 && out[used - 1] != '/')
                used--;
            if (used > 0)
                used--;
            continue;
        }

        size_t count = strlen(part);
        if (used + (used != 0) + count >= capacity)
            return 0;
        if (used != 0)
            out[used++] = '/';
        memcpy(out + used, part, count);
        used += count;
    }

    out[used] = '\0';
    return used != 0;
}

static int extension_candidate(const char *file, const char *stem, size_t length) {
    return strncmp(file, stem, length) == 0 && file[length] == '.' &&
           strchr(file + length, '/') == NULL;
}

/* The files a lookup scans. Sorted lists narrow each scan to the run of
 * files that share its prefix; unsorted lists scan everything. Each scan
 * still checks its own match rule, so both give the same answer. */
typedef struct {
    char *const *files;
    size_t count;
    bool sorted;
} file_list;

/* First index whose file is not less than the length-byte prefix. */
static size_t lower_bound(const file_list *list, const char *prefix, size_t length) {
    size_t lo = 0;
    size_t hi = list->count;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (strncmp(list->files[mid], prefix, length) < 0) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    return lo;
}

/* [*lo, *hi) holds every file that starts with the length-byte prefix. */
static void prefix_range(const file_list *list, const char *prefix, size_t length, size_t *lo, size_t *hi) {
    *lo = 0;
    *hi = list->count;
    if (!list->sorted) {
        return;
    }

    *lo = lower_bound(list, prefix, length);
    *hi = *lo;
    while (*hi < list->count && strncmp(list->files[*hi], prefix, length) == 0) {
        (*hi)++;
    }
}

static const char *exact_file(const file_list *list, const char *path) {
    size_t lo = 0;
    size_t hi = 0;
    prefix_range(list, path, strlen(path), &lo, &hi);

    for (size_t i = lo; i < hi; i++) {
        if (strcmp(list->files[i], path) == 0)
            return list->files[i];
    }
    return NULL;
}

/* Returns a matching file string borrowed from the import cache, or NULL. */
/* A .js or .jsx specifier can name TypeScript source: the single .ts or .tsx
 * file with the same stem, if exactly one exists. */
static const char *typescript_source(const char *normalized, size_t stem, const file_list *list) {
    size_t lo = 0;
    size_t hi = 0;
    prefix_range(list, normalized, stem, &lo, &hi);

    const char *found = NULL;
    for (size_t i = lo; i < hi; i++) {
        const char *file = list->files[i];
        if (strncmp(file, normalized, stem) != 0)
            continue;
        if (strcmp(file + stem, ".ts") != 0 && strcmp(file + stem, ".tsx") != 0)
            continue;
        if (found != NULL)
            return NULL;
        found = file;
    }
    return found;
}

/* The single file that adds a source extension to normalized, if exactly one. */
static const char *unique_extension_match(const char *normalized, size_t length, const file_list *list, bool *ambiguous) {
    size_t lo = 0;
    size_t hi = 0;
    prefix_range(list, normalized, length, &lo, &hi);

    const char *found = NULL;
    for (size_t i = lo; i < hi; i++) {
        if (!extension_candidate(list->files[i], normalized, length))
            continue;
        if (found != NULL) {
            *ambiguous = true;
            return NULL;
        }
        found = list->files[i];
    }
    return found;
}

/* A directory import's entrypoint: index.<ext>, __init__.py, or mod.rs,
 * if exactly one exists. */
static const char *directory_entrypoint(const char *normalized, size_t length, const file_list *list) {
    char entry[4096];
    int written = snprintf(entry, sizeof entry, "%s/index", normalized);
    if (written < 0 || (size_t)written >= sizeof entry)
        return NULL;

    /* Every candidate lives under "<normalized>/". */
    size_t lo = 0;
    size_t hi = 0;
    prefix_range(list, entry, length + 1, &lo, &hi);

    const char *found = NULL;
    for (size_t i = lo; i < hi; i++) {
        const char *file = list->files[i];
        int match = extension_candidate(file, entry, (size_t)written);
        if (strncmp(file, normalized, length) == 0 && file[length] == '/') {
            match |= strcmp(file + length, "/__init__.py") == 0 || strcmp(file + length, "/mod.rs") == 0;
        }
        if (!match)
            continue;
        if (found != NULL)
            return NULL;
        found = file;
    }
    return found;
}

static const char *resolve_in(const char *source, const char *import, const file_list *list) {
    char normalized[4096];
    if (!relative_path(source, import, normalized, sizeof normalized))
        return NULL;

    const char *exact = exact_file(list, normalized);
    if (exact != NULL)
        return exact;

    const char *dot = strrchr(normalized, '.');
    const char *slash = strrchr(normalized, '/');
    if (dot != NULL && (slash == NULL || dot > slash)) {
        /* Explicit extensions other than .js/.jsx are exact; never broaden
         * missing headers or packages. */
        if (strcmp(dot, ".js") != 0 && strcmp(dot, ".jsx") != 0)
            return NULL;
        return typescript_source(normalized, (size_t)(dot - normalized), list);
    }

    /* An ambiguous extension match stops here rather than guessing. */
    size_t length = strlen(normalized);
    bool ambiguous = false;
    const char *found = unique_extension_match(normalized, length, list, &ambiguous);
    if (found != NULL || ambiguous)
        return found;

    return directory_entrypoint(normalized, length, list);
}

const char *cberg_graph_relative_file(const char *source, const char *import, char *const *files, size_t count) {
    file_list list = {.files = files, .count = count, .sorted = false};
    return resolve_in(source, import, &list);
}

const char *cberg_graph_relative_file_sorted(const char *source, const char *import, char *const *files, size_t count) {
    file_list list = {.files = files, .count = count, .sorted = true};
    return resolve_in(source, import, &list);
}
