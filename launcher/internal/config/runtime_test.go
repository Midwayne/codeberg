package config

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestPackagedRuntimePrependsBundledBinPath(t *testing.T) {
	dist := t.TempDir()
	writeArtifacts(t, dist)

	bin := filepath.Join(dist, "bin")
	if err := os.MkdirAll(bin, 0o755); err != nil {
		t.Fatal(err)
	}

	c := &Config{Dist: dist}
	for _, env := range []map[string]string{c.AgentEnv(), c.DaemonEnv()} {
		if !strings.HasPrefix(env["PATH"], bin+string(os.PathListSeparator)) {
			t.Fatalf("child PATH does not prefer bundled tools: %q", env["PATH"])
		}
	}
}

func TestSourceRuntimeLeavesPathUntouched(t *testing.T) {
	c := &Config{Repo: t.TempDir()}
	for _, env := range []map[string]string{c.AgentEnv(), c.DaemonEnv()} {
		if _, ok := env["PATH"]; ok {
			t.Fatalf("source runtime should not override PATH: %q", env["PATH"])
		}
	}
}
