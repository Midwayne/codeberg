package bootstrap

import (
	"os"
	"path/filepath"
	"testing"

	"codeberg.org/codeberg/launcher/internal/config"
)

func TestRustSourceBackend(t *testing.T) {
	t.Setenv("CODEBERG_BACKEND", "")
	c := &config.Config{Repo: t.TempDir()}
	first := sourceComponents(c, false)[0]
	if first.target != "build-rust" || !first.needed {
		t.Fatalf("unexpected build %+v", first)
	}
	daemon := c.BackendArtifacts(c.Repo).DaemonBin
	if err := os.MkdirAll(filepath.Dir(daemon), 0o755); err != nil {
		t.Fatal(err)
	}

	if err := os.WriteFile(daemon, nil, 0o755); err != nil {
		t.Fatal(err)
	}

	if sourceComponents(c, false)[0].needed || !sourceComponents(c, true)[0].needed {
		t.Fatal("only a forced rebuild should require rebuilding the Rust daemon")
	}
}
