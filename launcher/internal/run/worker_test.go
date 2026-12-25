package run

import (
	"path/filepath"
	"testing"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/searxng"
)

func TestWorkerUsesLaunchedBinaryAndHonoursOptOut(t *testing.T) {
	c := &config.Config{Home: t.TempDir()}
	binary := filepath.Join(t.TempDir(), "codeberg-d")
	search := &searxng.ControlServer{}
	for _, tc := range []struct{ setting, want string }{
		{"", binary},
		{"off", ""},
	} {
		t.Setenv("CODEBERG_AGENT_WORKER", tc.setting)
		env := frontEndEnv(c, search, Updates{}, binary)
		if got, ok := env["CODEBERG_AGENT_WORKER"]; !ok || got != tc.want {
			t.Fatalf("worker setting %q: got %q, want %q", tc.setting, got, tc.want)
		}
	}
}
