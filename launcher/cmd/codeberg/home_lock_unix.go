//go:build unix

package main

import (
	"errors"
	"fmt"
	"os"
	"syscall"
)

// Lock the directory itself so aliases share ownership and no stale lock
// file needs removal. The descriptor closes on exec during an update.
func lockRuntimeHome(home string) (*os.File, error) {
	if err := os.MkdirAll(home, 0o700); err != nil {
		return nil, fmt.Errorf("create Codeberg home: %w", err)
	}

	dir, err := os.Open(home)
	if err != nil {
		return nil, fmt.Errorf("open Codeberg home: %w", err)
	}

	if err := syscall.Flock(int(dir.Fd()), syscall.LOCK_EX|syscall.LOCK_NB); err != nil {
		dir.Close()
		if errors.Is(err, syscall.EWOULDBLOCK) {
			return nil, fmt.Errorf("Codeberg is already running in %s. Stop it first or choose a different --home: %w", home, errHomeLocked)
		}

		return nil, fmt.Errorf("choose a local --home that supports directory locking: %w", err)
	}

	return dir, nil
}
