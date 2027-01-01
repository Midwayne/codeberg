package main

import (
	"errors"
	"os"
	"path/filepath"
	"runtime"
	"testing"
)

func TestHomeLockExcludesSameHomeAndAllowsIndependentHomes(t *testing.T) {
	root := t.TempDir()
	home := filepath.Join(root, "new")
	secondPath := home

	owner, err := lockRuntimeHome(home)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = owner.Close() })

	alias := filepath.Join(root, "alias")
	if err := os.Symlink(home, alias); err == nil {
		secondPath = alias
	} else if runtime.GOOS != "windows" {
		t.Fatal(err)
	}

	if _, err := lockRuntimeHome(secondPath); !errors.Is(err, errHomeLocked) {
		t.Fatalf("second owner lock error = %v; want errHomeLocked", err)
	}

	independent, err := lockRuntimeHome(filepath.Join(root, "other"))
	if err != nil {
		t.Fatal(err)
	}
	defer independent.Close()

	if err := owner.Close(); err != nil {
		t.Fatal(err)
	}

	restarted, err := lockRuntimeHome(secondPath)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = restarted.Close() })
}
