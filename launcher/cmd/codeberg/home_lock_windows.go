//go:build windows

package main

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"syscall"
	"unsafe"
)

var (
	kernel32       = syscall.NewLazyDLL("kernel32.dll")
	procLockFileEx = kernel32.NewProc("LockFileEx")
)

const (
	lockfileFailImmediately = 0x00000001
	lockfileExclusiveLock   = 0x00000002
	errLockViolation        = syscall.Errno(33)
)

// Lock a sentinel file inside home via LockFileEx so multiple launchers cannot
// share the same home directory on Windows. Closing the file releases the lock.
func lockRuntimeHome(home string) (*os.File, error) {
	if info, err := os.Stat(home); err != nil || !info.IsDir() {
		if err := os.MkdirAll(home, 0o700); err != nil {
			return nil, fmt.Errorf("create Codeberg home: %w", err)
		}
	}

	lockPath := filepath.Join(home, ".home.lock")
	file, err := os.OpenFile(lockPath, os.O_CREATE|os.O_RDWR, 0o600)
	if err != nil {
		return nil, fmt.Errorf("open Codeberg home lock: %w", err)
	}

	if err := tryLockHomeFile(file); err != nil {
		file.Close()
		if errors.Is(err, errHomeLocked) {
			return nil, fmt.Errorf("Codeberg is already running in %s. Stop it first or choose a different --home: %w", home, errHomeLocked)
		}

		return nil, fmt.Errorf("choose a local --home that supports file locking: %w", err)
	}

	return file, nil
}

func tryLockHomeFile(file *os.File) error {
	var overlapped syscall.Overlapped
	flags := uintptr(lockfileExclusiveLock | lockfileFailImmediately)
	r1, _, err := procLockFileEx.Call(
		file.Fd(),
		flags,
		0,
		1,
		0,
		uintptr(unsafe.Pointer(&overlapped)),
	)
	if r1 != 0 {
		return nil
	}

	if errors.Is(err, errLockViolation) {
		return errHomeLocked
	}

	return err
}
