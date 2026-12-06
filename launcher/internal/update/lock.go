package update

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"syscall"
	"time"
)

// lockPoll is how often a launcher retries the releases lock while another
// holds it.
const lockPoll = 50 * time.Millisecond

// lockReleases serializes pruning with placing or reusing a release, across
// every launcher sharing releases, so a release is never chosen while it is
// being claimed. It gives up when ctx is done. Call the returned function to
// unlock.
func lockReleases(ctx context.Context, releases string) (unlock func(), err error) {
	file, err := os.OpenFile(filepath.Join(releases, ".lock"), os.O_CREATE|os.O_RDWR, 0o644)
	if err != nil {
		return nil, err
	}

	for {
		err := syscall.Flock(int(file.Fd()), syscall.LOCK_EX|syscall.LOCK_NB)
		if err == nil {
			// Closing the file releases the lock.
			return func() { _ = file.Close() }, nil
		}

		if !errors.Is(err, syscall.EWOULDBLOCK) {
			_ = file.Close()

			return nil, err
		}

		select {
		case <-ctx.Done():
			_ = file.Close()

			return nil, ctx.Err()
		case <-time.After(lockPoll):
		}
	}
}

// lockForInstall is lockReleases for an install, which goes ahead unlocked
// where the lock is unavailable, as on a file system without flock, or not
// needed: pruning, which takes it too, never runs on a network file system.
func lockForInstall(ctx context.Context, releases string) (unlock func(), err error) {
	if networkFilesystem(releases) {
		return func() {}, nil
	}

	unlock, err = lockReleases(ctx, releases)
	if err == nil {
		return unlock, nil
	}

	if ctx.Err() != nil {
		return nil, ctx.Err()
	}

	return func() {}, nil
}
