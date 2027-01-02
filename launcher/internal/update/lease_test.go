package update

import (
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestLeasesStayFreshForTheRunningAndPendingRelease(t *testing.T) {
	_, release := releasesForTest(t)
	running := release("v1.2.0-test-a")
	pending := release("v1.3.0-test-b")
	replaced := release("v1.2.5-test-c")

	set := &leaseSet{}
	set.start(filepath.Join(running, "bin", "codeberg"), 10*time.Millisecond)
	set.restartInto(replaced)
	set.restartInto(pending)

	// Age every lease, then let the renewal catch up.
	old := time.Now().Add(-2 * leaseTerm)
	for _, dir := range []string{running, pending, replaced} {
		if err := os.Chtimes(filepath.Join(dir, leaseName), old, old); err != nil {
			t.Fatal(err)
		}
	}
	time.Sleep(100 * time.Millisecond)

	now := time.Now()
	if !leased(running, now) || !leased(pending, now) {
		t.Fatal("a running launcher let a release it needs expire")
	}
	if leased(replaced, now) {
		t.Fatal("a replaced download stayed leased")
	}
}

func TestLeasesTouchNothingOutsideAnInstalledRelease(t *testing.T) {
	checkout := t.TempDir()
	launcher := filepath.Join(checkout, "launcher", "bin", "codeberg")
	if err := os.MkdirAll(filepath.Dir(launcher), 0o755); err != nil {
		t.Fatal(err)
	}

	(&leaseSet{}).start(launcher, time.Hour)

	if _, err := os.Stat(filepath.Join(checkout, "launcher", leaseName)); !os.IsNotExist(err) {
		t.Fatal("a source checkout was given a lease file")
	}
}

func releasesForTest(t *testing.T) (string, func(name string) string) {
	root, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}

	releases := filepath.Join(root, "releases")
	if err := os.Mkdir(releases, 0o755); err != nil {
		t.Fatal(err)
	}

	release := func(name string) string {
		dir := filepath.Join(releases, name)
		if err := os.MkdirAll(filepath.Join(dir, "bin"), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, "bin", "codeberg"), nil, 0o755); err != nil {
			t.Fatal(err)
		}

		// Last used long ago, unless a test renews it.
		lease := filepath.Join(dir, leaseName)
		old := time.Now().Add(-2 * leaseTerm)
		if err := os.WriteFile(lease, nil, 0o644); err != nil {
			t.Fatal(err)
		}
		if err := os.Chtimes(lease, old, old); err != nil {
			t.Fatal(err)
		}

		return dir
	}

	return releases, release
}
