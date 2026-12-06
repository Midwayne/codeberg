package update

import (
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"testing"
	"time"
)

func TestPruneReleasesKeepsOnlyWhatRunsOrStarts(t *testing.T) {
	releases, release := releasesForTest(t)

	oldest := release("v1.0.0-test-a")
	running := release("v1.1.0-test-b")
	newest := release("v1.2.0-test-c")
	elsewhere := release("v1.0.5-test-d")
	other := filepath.Join(releases, "notes")
	if err := os.Mkdir(other, 0o755); err != nil {
		t.Fatal(err)
	}

	// Another Codeberg instance still runs from an older release.
	instance := exec.Command("sh", "-c", "sleep 60; :", filepath.Join(elsewhere, "bin", "codeberg"))
	if err := instance.Start(); err != nil {
		t.Fatal(err)
	}
	defer func() {
		_ = instance.Process.Kill()
		_ = instance.Wait()
	}()

	// The command points at the newest release, which pruning always keeps.
	link := filepath.Join(t.TempDir(), "codeberg")
	if err := os.Symlink(filepath.Join(newest, "bin", "codeberg"), link); err != nil {
		t.Fatal(err)
	}

	pruneReleases(context.Background(), releases, []string{link}, running)

	if _, err := os.Stat(oldest); !os.IsNotExist(err) {
		t.Fatal("an unused older release was kept")
	}
	if trash, _ := filepath.Glob(filepath.Join(releases, trashPrefix+"*")); len(trash) != 0 {
		t.Fatalf("removal left %v behind", trash)
	}
	for _, dir := range []string{running, newest, elsewhere, other} {
		if _, err := os.Stat(dir); err != nil {
			t.Fatalf("%s was removed", filepath.Base(dir))
		}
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

func TestPruneKeepsReleasesALauncherLeasedRecently(t *testing.T) {
	releases, release := releasesForTest(t)
	running := release("v1.2.0-test-a")
	pending := release("v1.3.0-test-b")
	expired := release("v1.3.1-test-c")

	// Another launcher, perhaps in a container whose processes cannot be
	// seen here, will restart into pending. Nothing renewed expired's lease.
	if err := renewLease(pending); err != nil {
		t.Fatal(err)
	}
	if err := renewLease(expired); err != nil {
		t.Fatal(err)
	}
	old := time.Now().Add(-leaseTerm - time.Minute)
	if err := os.Chtimes(filepath.Join(expired, leaseName), old, old); err != nil {
		t.Fatal(err)
	}

	pruneReleases(context.Background(), releases, nil, running)

	if _, err := os.Stat(pending); err != nil {
		t.Fatal("a release another launcher will restart into was removed")
	}
	if _, err := os.Stat(expired); !os.IsNotExist(err) {
		t.Fatal("a release whose lease expired was kept")
	}
}

func TestPruneWaitsWhileAnInstallReusesARelease(t *testing.T) {
	releases, release := releasesForTest(t)
	older := release("v1.0.0-test-a")
	running := release("v1.1.0-test-b")

	unlock, err := lockReleases(context.Background(), releases)
	if err != nil {
		t.Fatal(err)
	}

	pruned := make(chan struct{})
	go func() {
		pruneReleases(context.Background(), releases, nil, running)
		close(pruned)
	}()

	time.Sleep(100 * time.Millisecond)
	if _, err := os.Stat(older); err != nil {
		t.Fatal("pruning removed a release while an install held the lock")
	}

	unlock()
	<-pruned

	if _, err := os.Stat(older); !os.IsNotExist(err) {
		t.Fatal("the older release was kept once the lock was free")
	}
}

func TestPruneCutShortByQuittingFinishesAtTheNextStart(t *testing.T) {
	releases, release := releasesForTest(t)
	older := release("v1.0.0-test-a")
	running := release("v1.1.0-test-b")

	quit, cancel := context.WithCancel(context.Background())
	cancel()

	// Claimed, so no launcher can choose it, then quitting stops the removal.
	claimed := claimUnused(context.Background(), releases, nil, []string{running})
	for _, trash := range claimed {
		removeTree(quit, trash)
	}

	if _, err := os.Stat(older); !os.IsNotExist(err) {
		t.Fatal("an unused release was left where a launcher could choose it")
	}
	trash := filepath.Join(releases, trashPrefix+filepath.Base(older))
	if _, err := os.Stat(trash); err != nil {
		t.Fatal("quitting did not stop the removal")
	}

	removeTrash(context.Background(), releases)

	if _, err := os.Stat(trash); !os.IsNotExist(err) {
		t.Fatal("the unfinished removal was not completed")
	}
}

func TestNothingIsPrunedOnANetworkFilesystem(t *testing.T) {
	releases, release := releasesForTest(t)
	older := release("v1.0.0-test-a")
	running := release("v1.1.0-test-b")

	onNetwork(t)
	pruneReleases(context.Background(), releases, nil, running)

	if _, err := os.Stat(older); err != nil {
		t.Fatal("a release another machine may run was removed")
	}
}

// onNetwork makes every directory look like it is on a network filesystem.
func onNetwork(t *testing.T) {
	shared := networkFilesystem
	networkFilesystem = func(string) bool { return true }
	t.Cleanup(func() { networkFilesystem = shared })
}

func TestPruningGivesUpOnTheLockWhenQuitting(t *testing.T) {
	releases, _ := releasesForTest(t)

	unlock, err := lockReleases(context.Background(), releases)
	if err != nil {
		t.Fatal(err)
	}
	defer unlock()

	quit, cancel := context.WithTimeout(context.Background(), 100*time.Millisecond)
	defer cancel()

	if _, err := lockReleases(quit, releases); err == nil {
		t.Fatal("took a lock another launcher holds")
	}
}

func TestPruneGivesAReleaseFromBeforeLeasesAnHour(t *testing.T) {
	releases, release := releasesForTest(t)
	running := release("v2.1.0-test-a")
	older := release("v2.0.1-test-b")

	// Installed before leases existed; an older launcher may be starting
	// from it, not yet visible to ps.
	if err := os.Remove(filepath.Join(older, leaseName)); err != nil {
		t.Fatal(err)
	}

	pruneReleases(context.Background(), releases, nil, running)

	if !leased(older, time.Now()) {
		t.Fatal("a release from before leases was removed, or not given its hour")
	}

	// Once that hour is up, it goes.
	old := time.Now().Add(-2 * leaseTerm)
	if err := os.Chtimes(filepath.Join(older, leaseName), old, old); err != nil {
		t.Fatal(err)
	}

	pruneReleases(context.Background(), releases, nil, running)
	if _, err := os.Stat(older); !os.IsNotExist(err) {
		t.Fatal("a release from before leases was kept after its hour")
	}
}

func TestPruneKeepsWhatEveryCommandLinkStarts(t *testing.T) {
	releases, release := releasesForTest(t)
	running := release("v2.1.0-test-a")
	other := release("v2.0.1-test-b")

	// A second install of the command, such as in /usr/local/bin.
	link := filepath.Join(t.TempDir(), "codeberg")
	if err := os.Symlink(filepath.Join(other, "bin", "codeberg"), link); err != nil {
		t.Fatal(err)
	}

	pruneReleases(context.Background(), releases, []string{filepath.Join(t.TempDir(), "missing"), link}, running)

	if _, err := os.Stat(other); err != nil {
		t.Fatal("the release another command link starts was removed")
	}
}
