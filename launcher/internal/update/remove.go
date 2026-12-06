package update

import (
	"context"
	"io/fs"
	"os"
	"path/filepath"
)

// removeTree deletes dir deepest first, stopping when ctx is done, so quitting
// is not held up by a large release on a slow disk. What is left is removed
// by a later call.
func removeTree(ctx context.Context, dir string) {
	var paths []string

	_ = filepath.WalkDir(dir, func(path string, _ fs.DirEntry, _ error) error {
		if ctx.Err() != nil {
			return filepath.SkipAll
		}

		paths = append(paths, path)

		return nil
	})

	for i := len(paths) - 1; i >= 0; i-- {
		if ctx.Err() != nil {
			return
		}

		_ = os.Remove(paths[i])
	}
}

// removeTrash finishes deleting releases that earlier pruning claimed.
func removeTrash(ctx context.Context, releases string) {
	matches, _ := filepath.Glob(filepath.Join(releases, trashPrefix+"*"))

	for _, trash := range matches {
		removeTree(ctx, trash)
	}
}
