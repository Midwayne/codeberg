package update

import (
	"context"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestRemoveStaleStagingKeepsDownloadsStillBeingWritten(t *testing.T) {
	releases := t.TempDir()
	active := filepath.Join(releases, ".update.123")
	abandoned := filepath.Join(releases, ".update.456")
	crashedInstaller := filepath.Join(releases, ".install.Ab12Cd")
	release := filepath.Join(releases, "v1.0.0-linux-x64-abc")

	for _, dir := range []string{active, abandoned, crashedInstaller, release} {
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
	}

	// Its launcher stopped writing two hours ago, wherever it ran; the
	// active one's archive was written a moment ago.
	old := time.Now().Add(-2 * time.Hour)
	if err := os.WriteFile(filepath.Join(active, "archive"), nil, 0o644); err != nil {
		t.Fatal(err)
	}
	for _, dir := range []string{active, abandoned, crashedInstaller, release} {
		if err := os.Chtimes(dir, old, old); err != nil {
			t.Fatal(err)
		}
	}

	removeStaleStaging(context.Background(), releases, time.Now())

	for _, dir := range []string{abandoned, crashedInstaller} {
		if _, err := os.Stat(dir); !os.IsNotExist(err) {
			t.Fatalf("%s was kept", filepath.Base(dir))
		}
	}
	for _, dir := range []string{active, release} {
		if _, err := os.Stat(dir); err != nil {
			t.Fatalf("%s was removed", filepath.Base(dir))
		}
	}
}
