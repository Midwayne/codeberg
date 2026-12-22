package bootstrap

import (
	"os"
	"path/filepath"
	"testing"

	"codeberg.org/codeberg/launcher/internal/config"
)

func TestRustSourceBackend(t *testing.T) {
	t.Setenv("CODEBERG_BACKEND", "rust")
	c := &config.Config{Repo: t.TempDir()}
	first := sourceComponents(c, false)[0]
	if first.target != "build-rust" || !first.needed || first.after != nil {
		t.Fatalf("unexpected build %+v", first)
	}
	dir := filepath.Join(c.Repo, "target", "release")
	if err := os.MkdirAll(dir, 0755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "codeberg-d"), nil, 0755); err != nil {
		t.Fatal(err)
	}
	if sourceComponents(c, false)[0].needed || !sourceComponents(c, true)[0].needed {
		t.Fatal("only a forced rebuild should require rebuilding the Rust daemon")
	}
}
