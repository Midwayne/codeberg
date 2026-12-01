package git

import (
	"maps"
	"slices"
	"strconv"
	"strings"
)

// ParseDiffHunks maps path -> set of changed 1-based line numbers from
// unified diff output (typically git diff -U0).
func ParseDiffHunks(diff string) map[string]map[uint32]struct{} {
	out := map[string]map[uint32]struct{}{}
	var path string

	for line := range strings.SplitSeq(diff, "\n") {
		if after, ok := strings.CutPrefix(line, "+++ b/"); ok {
			path = after
			if _, ok := out[path]; !ok {
				out[path] = map[uint32]struct{}{}
			}

			continue
		}

		if strings.HasPrefix(line, "+++ /dev/null") {
			path = ""
			continue
		}

		if !strings.HasPrefix(line, "@@") || path == "" {
			continue
		}

		start, count, ok := parseHunkRange(line)
		if !ok {
			continue
		}

		for i := range count {
			out[path][uint32(start+i)] = struct{}{}
		}
	}
	return out
}

// DiffPaths returns changed paths in sorted order from a ParseDiffHunks map.
func DiffPaths(hunks map[string]map[uint32]struct{}) []string {
	if len(hunks) == 0 {
		return nil
	}

	return slices.Sorted(maps.Keys(hunks))
}

func parseHunkRange(line string) (uint64, uint64, bool) {
	// @@ -a,b +c,d @@  or  @@ -a +c @@
	_, after, ok := strings.Cut(line, "+")
	if !ok {
		return 0, 0, false
	}

	rest := after
	end := strings.IndexAny(rest, " ,")
	if end < 0 {
		return 0, 0, false
	}

	startStr := rest[:end]
	start, err := strconv.ParseUint(startStr, 10, 32)
	if err != nil || start == 0 {
		return 0, 0, false
	}

	count := uint64(1)
	if end < len(rest) && rest[end] == ',' {
		after := rest[end+1:]
		cend := strings.IndexAny(after, " @")
		if cend < 0 {
			cend = len(after)
		}

		if c, e := strconv.ParseUint(after[:cend], 10, 32); e == nil {
			count = c
		}
	}

	if count == 0 {
		// Pure deletion hunk — treat the surrounding line as touched.
		count = 1
	}

	return start, count, true
}
