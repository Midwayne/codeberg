package main

import (
	"errors"
	"os"
	"path/filepath"
	"syscall"
	"testing"
)

func TestHomeLockExcludesAliasesButAllowsIndependentHomes(t *testing.T) {
	root := t.TempDir()
	home := filepath.Join(root, "new")
	alias := filepath.Join(root, "alias")
	if err := os.Symlink(home, alias); err != nil {
		t.Fatal(err)
	}

	owner, err := lockRuntimeHome(home)
	if err != nil {
		t.Fatal(err)
	}

	if _, err := lockRuntimeHome(alias); !errors.Is(err, syscall.EWOULDBLOCK) {
		t.Fatalf("second owner through alias: %v", err)
	}

	independent, err := lockRuntimeHome(filepath.Join(root, "other"))
	if err != nil {
		t.Fatal(err)
	}
	defer independent.Close()

	if err := owner.Close(); err != nil {
		t.Fatal(err)
	}

	restarted, err := lockRuntimeHome(alias)
	if err != nil {
		t.Fatal(err)
	}
	restarted.Close()
}
