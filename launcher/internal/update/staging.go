package update

import (
	"context"
	"io/fs"
	"path/filepath"
	"time"
)

// stagingPrefix starts every staging directory's name; install.sh stages
// under installerPrefix.
const (
	stagingPrefix   = ".update."
	installerPrefix = ".install."
)

// staleAfter is how long a staging directory may go untouched before it is
// taken as abandoned, as after a crash or SIGKILL mid-download. A download
// writes as data arrives and fails after a minute without any, so a live one
// is never this quiet. The rule is time-based, so it holds for a launcher on
// another machine or in another container as well.
const staleAfter = time.Hour

// stagingPattern names a new staging directory for os.MkdirTemp.
func stagingPattern() string {
	return stagingPrefix + "*"
}

// removeStaleStaging deletes the launcher's and the installer's staging
// directories untouched for staleAfter, stopping when ctx is done.
func removeStaleStaging(ctx context.Context, releases string, now time.Time) {
	matches, _ := filepath.Glob(filepath.Join(releases, stagingPrefix+"*"))
	installs, _ := filepath.Glob(filepath.Join(releases, installerPrefix+"*"))
	matches = append(matches, installs...)

	for _, dir := range matches {
		if now.Sub(lastWrite(dir)) > staleAfter {
			removeTree(ctx, dir)
		}
	}
}

// lastWrite is the newest modification time of dir or anything inside it.
func lastWrite(dir string) time.Time {
	var newest time.Time

	_ = filepath.WalkDir(dir, func(_ string, entry fs.DirEntry, err error) error {
		if err != nil {
			return nil
		}

		if info, err := entry.Info(); err == nil && info.ModTime().After(newest) {
			newest = info.ModTime()
		}

		return nil
	})

	return newest
}
