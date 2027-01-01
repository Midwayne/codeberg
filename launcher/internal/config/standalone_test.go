package config

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestNormalizeWebRuntimeAcceptsAliasesAndRejectsUnknown(t *testing.T) {
	cases := []struct {
		input string
		want  string
		ok    bool
	}{
		{"", DefaultWebRuntime(), true},
		{"node", "node", true},
		{" NODE ", "node", true},
		{"rust", "rust", true},
		{"standalone", "standalone", true},
		{"daemon", "standalone", true},
		{"lazy", "standalone", true},
		{" Lazy ", "standalone", true},
		{"unknown", "", false},
	}

	for _, tc := range cases {
		got, ok := NormalizeWebRuntime(tc.input)
		if got != tc.want || ok != tc.ok {
			t.Fatalf("NormalizeWebRuntime(%q) = (%q, %v); want (%q, %v)", tc.input, got, ok, tc.want, tc.ok)
		}
	}

	for _, tc := range []struct {
		goos string
		want string
	}{
		{"linux", "standalone"},
		{"darwin", "standalone"},
		{"windows", "node"},
	} {
		if got := defaultWebRuntime(tc.goos); got != tc.want {
			t.Fatalf("defaultWebRuntime(%q) = %q; want %q", tc.goos, got, tc.want)
		}
	}
}

func TestWebRuntimeDefaultsToPlatformRuntimeAndLoadsExecutionIdleMS(t *testing.T) {
	t.Setenv(KeyWebRuntime, "")
	t.Setenv(KeyExecutionIdleMS, "")

	home := t.TempDir()
	cfgPath := filepath.Join(home, "config")
	if err := os.WriteFile(cfgPath, []byte("CODEBERG_EXECUTION_IDLE_MS=45000\n"), 0o600); err != nil {
		t.Fatal(err)
	}

	c, err := Load(Overrides{Home: home, ConfigFile: cfgPath})
	if err != nil {
		t.Fatal(err)
	}

	if want := DefaultWebRuntime(); c.WebRuntime != want {
		t.Fatalf("WebRuntime = %q; want %q", c.WebRuntime, want)
	}

	if c.ExecutionIdleMS != "45000" {
		t.Fatalf("ExecutionIdleMS = %q; want 45000", c.ExecutionIdleMS)
	}

	if !IsKnownKey(KeyExecutionIdleMS) {
		t.Fatalf("%s must be a recognized config key", KeyExecutionIdleMS)
	}

	if got, ok := c.Get(KeyExecutionIdleMS); !ok || got != "45000" {
		t.Fatalf("Get(%s) = (%q, %v); want (45000, true)", KeyExecutionIdleMS, got, ok)
	}

	if !strings.Contains(c.Summary(), KeyExecutionIdleMS) {
		t.Fatalf("Summary() omitted %s when configured", KeyExecutionIdleMS)
	}

	t.Setenv(KeyExecutionIdleMS, "1500")
	c, err = Load(Overrides{Home: home, ConfigFile: cfgPath})
	if err != nil {
		t.Fatal(err)
	}

	if c.ExecutionIdleMS != "1500" {
		t.Fatalf("env override ExecutionIdleMS = %q; want 1500", c.ExecutionIdleMS)
	}
}

func TestLocateArtifactsIncludesExecutionScript(t *testing.T) {
	root := t.TempDir()
	a := LocateArtifacts(root)
	want := filepath.Join(root, "agent", "dist", "execution.js")

	if a.ExecutionScript != want {
		t.Fatalf("ExecutionScript = %q; want %q", a.ExecutionScript, want)
	}

	c := &Config{Repo: root}
	if got := c.BackendArtifacts(root).ExecutionScript; got != want {
		t.Fatalf("BackendArtifacts.ExecutionScript = %q; want %q", got, want)
	}
}

func TestStandaloneDaemonEnvForwardsAgentExecutionSettingsAndPreservesDaemonKeys(t *testing.T) {
	modelDir := filepath.Join(t.TempDir(), "qwen3-fp16-mlx")
	c := &Config{
		Home:            t.TempDir(),
		HTTPPort:        "48080",
		DaemonURL:       "http://127.0.0.1:48080",
		WebPort:         "48088",
		Model:           "anthropic:claude-haiku-4-5",
		ExecutionIdleMS: "1500",
		Vector:          true,
		EmbedBackend:    "mlx",
		EmbedModel:      filepath.Join(modelDir, "model.safetensors"),
		IndexPath:       filepath.Join(t.TempDir(), "codeberg.usearch"),
		WebUse:          true,
		LearningUse:     false,
		McpUse:          true,
		McpConfig:       "/tmp/extra-mcp.json",
		DbmcpUse:        true,
		DbmcpSpec:       "/tmp/spec.yml",
		DbmcpBin:        "/tmp/dbmcp",
		ScriptUse:       true,
		ScriptPython:    "/usr/bin/python3",
		ScriptMcp:       "docs",
		Passthrough:     map[string]string{"ANTHROPIC_API_KEY": "sk-ant-test"},
	}

	// Regular DaemonEnv must never expose LLM provider secrets or execution idle timeout.
	regular := c.DaemonEnv()
	if _, leaked := regular["ANTHROPIC_API_KEY"]; leaked {
		t.Fatal("regular DaemonEnv must not contain provider API keys")
	}

	if _, ok := regular[KeyExecutionIdleMS]; ok {
		t.Fatal("regular DaemonEnv must not include standalone execution idle timeout")
	}

	env := c.StandaloneDaemonEnv()
	checks := map[string]string{
		KeyHome:             c.Home,
		KeyHTTPPort:         "48080",
		KeyDaemonURL:        "http://127.0.0.1:48080",
		KeyModel:            "anthropic:claude-haiku-4-5",
		KeyExecutionIdleMS:  "1500",
		KeyEmbedModel:       modelDir,
		KeyWebUse:           "true",
		KeyLearningUse:      "false",
		KeyMcpUse:           "true",
		KeyMcpConfig:        "/tmp/extra-mcp.json",
		KeyDbmcpUse:         "true",
		KeyDbmcpSpec:        "/tmp/spec.yml",
		KeyDbmcpBin:         "/tmp/dbmcp",
		KeyScriptUse:        "true",
		KeyScriptPython:     "/usr/bin/python3",
		KeyScriptMcp:        "docs",
		"ANTHROPIC_API_KEY": "sk-ant-test",
	}

	for key, want := range checks {
		if got := env[key]; got != want {
			t.Fatalf("StandaloneDaemonEnv[%s] = %q; want %q", key, got, want)
		}
	}

	c.ExecutionIdleMS = ""
	c.Model = ""
	c.DaemonURL = ""
	trimmed := c.StandaloneDaemonEnv()
	for _, omitted := range []string{KeyExecutionIdleMS, KeyModel, KeyDaemonURL} {
		if _, exists := trimmed[omitted]; exists {
			t.Fatalf("StandaloneDaemonEnv should omit empty %s", omitted)
		}
	}
}
