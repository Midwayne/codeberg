package run

import (
	"io"
	"os"
	"path/filepath"
	"slices"
	"testing"

	"codeberg.org/codeberg/launcher/internal/config"
)

func TestRuntimeHelpersIgnoreInheritedControlSettings(t *testing.T) {
	directory := t.TempDir()
	executable := filepath.Join(directory, "xdg-open")
	record := filepath.Join(directory, "opened")
	script := `#!/bin/sh
test -z "${CODEBERG_UPDATE_CONTROL_TOKEN+x}${CODEBERG_UPDATE_CONTROL_URL+x}" || exit 1
test -z "${CODEBERG_SEARCH_CONTROL_TOKEN+x}${CODEBERG_SEARCH_CONTROL_URL+x}" || exit 2

case "$1" in
  --capabilities) printf '{"web_standalone":1}' ;;
  http:*) printf 'ok' > "$OPENER_RECORD" ;;
esac
`

	if err := os.WriteFile(executable, []byte(script), 0700); err != nil {
		t.Fatal(err)
	}

	t.Setenv("PATH", directory)
	t.Setenv("OPENER_RECORD", record)
	t.Setenv("CODEBERG_UPDATE_CONTROL_TOKEN", "stale")
	t.Setenv("CODEBERG_UPDATE_CONTROL_URL", "stale")
	t.Setenv("CODEBERG_SEARCH_CONTROL_TOKEN", "stale")
	t.Setenv("CODEBERG_SEARCH_CONTROL_URL", "stale")

	if _, ok := daemonCapabilities(executable); !ok {
		t.Error("capability probe rejected the inherited environment")
	}

	artifacts := config.Artifacts{DaemonBin: executable, WebUIDir: filepath.Join(directory, "web-ui", "dist")}
	cmd, err := startDaemon(artifacts, directory, &config.Config{}, io.Discard, webRuntime{})
	if err != nil {
		t.Fatal(err)
	}

	if err := cmd.Wait(); err != nil {
		t.Errorf("daemon rejected the inherited environment: %v", err)
	}

	openBrowser("http://127.0.0.1:48088")
	if _, err := os.Stat(record); err != nil {
		t.Error("browser opener did not run with a clean environment")
	}
}

func TestRuntimeEnvironmentRetainsExplicitControlOverrides(t *testing.T) {
	base := []string{
		"CODEBERG_SEARCH_CONTROL_TOKEN=stale",
		"CODEBERG_SEARCH_CONTROL_TOKEN=older",
		"CODEBERG_UPDATE_CONTROL_TOKEN=stale",
		"CODEBERG_UPDATE_CONTROL_TOKEN_EXTRA=other",
	}
	overrides := map[string]string{"CODEBERG_SEARCH_CONTROL_TOKEN": "current"}
	got := mergeEnv(base, overrides)
	want := []string{"CODEBERG_UPDATE_CONTROL_TOKEN_EXTRA=other", "CODEBERG_SEARCH_CONTROL_TOKEN=current"}

	if !slices.Equal(got, want) {
		t.Fatalf("unexpected child environment: %q", got)
	}
}
