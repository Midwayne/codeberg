// Package registry turns the directories given to `codeberg --root` into the
// keyed roots a run serves. The key (the root's basename, suffixed with a
// short path hash on collision) is the repo's human-facing identity: it
// appears in CODEBERG_ROOTS, search results, and tool arguments. Nothing is
// saved; projects added in the browser are the lasting list.
package registry

import (
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

// Entry is one served repository: a stable human-facing key and the resolved
// (symlink-free, absolute) root it names.
type Entry struct {
	Key  string
	Root string
}

// Resolve turns directory paths into entries, preserving input order and
// dropping repeats of the same resolved root.
func Resolve(dirs []string) ([]Entry, error) {
	taken := map[string]bool{}
	seen := map[string]bool{}
	var out []Entry

	for _, dir := range dirs {
		dir = strings.TrimSpace(dir)
		if dir == "" {
			continue
		}

		resolved, err := resolveRoot(dir)
		if err != nil {
			return nil, err
		}

		if seen[resolved] {
			continue
		}

		key := deriveKey(resolved, taken)
		seen[resolved] = true
		taken[key] = true
		out = append(out, Entry{Key: key, Root: resolved})
	}

	if len(out) == 0 {
		return nil, fmt.Errorf("no directories given")
	}

	return out, nil
}

func resolveRoot(root string) (string, error) {
	absolute, err := filepath.Abs(root)
	if err != nil {
		return "", err
	}

	resolved, err := filepath.EvalSymlinks(absolute)
	if err != nil {
		return "", err
	}

	info, err := os.Stat(resolved)
	if err != nil {
		return "", err
	}

	if !info.IsDir() {
		return "", fmt.Errorf("not a directory: %s", root)
	}

	return resolved, nil
}

// deriveKey names a repo after its directory. On a basename collision the key
// gains a short digest of the full path, stable across runs, so two same-named
// checkouts stay distinguishable. Tabs and newlines would split a
// CODEBERG_ROOTS record, so they are mapped away.
func deriveKey(resolved string, taken map[string]bool) string {
	base := strings.Map(func(r rune) rune {
		switch r {
		case '\t', '\n', '\r':
			return '-'
		}

		return r
	}, filepath.Base(resolved))

	if !taken[base] {
		return base
	}

	sum := sha256.Sum256([]byte(resolved))
	tag := hex.EncodeToString(sum[:])

	for n := 6; n <= len(tag); n += 6 {
		if key := base + "-" + tag[:n]; !taken[key] {
			return key
		}
	}

	return base + "-" + tag
}
