package config

import (
	"path/filepath"
	"testing"
)

func TestLocateArtifactsIncludesWebUIDir(t *testing.T) {
	root := t.TempDir()
	a := LocateArtifacts(root)
	want := filepath.Join(root, "web-ui", "dist")

	if a.WebUIDir != want {
		t.Fatalf("WebUIDir = %q; want %q", a.WebUIDir, want)
	}

	c := &Config{Repo: root}
	if got := c.BackendArtifacts(root).WebUIDir; got != want {
		t.Fatalf("BackendArtifacts.WebUIDir = %q; want %q", got, want)
	}
}

func TestStandaloneDaemonEnvForwardsAgentSettingsAndPreservesDaemonKeys(t *testing.T) {
	modelDir := filepath.Join(t.TempDir(), "qwen3-fp16-mlx")
	c := &Config{
		Home:         t.TempDir(),
		HTTPPort:     "48080",
		DaemonURL:    "http://127.0.0.1:48080",
		WebPort:      "48088",
		Model:        "anthropic:claude-haiku-4-5",
		Vector:       true,
		EmbedBackend: "mlx",
		EmbedModel:   filepath.Join(modelDir, "model.safetensors"),
		IndexPath:    filepath.Join(t.TempDir(), "codeberg.usearch"),
		WebUse:       true,
		LearningUse:  false,
		McpUse:       true,
		McpConfig:    "/tmp/extra-mcp.json",
		DbmcpUse:     true,
		DbmcpSpec:    "/tmp/spec.yml",
		DbmcpBin:     "/tmp/dbmcp",
		ScriptUse:    true,
		ScriptPython: "/usr/bin/python3",
		ScriptMcp:    "docs",
		Passthrough:  map[string]string{"ANTHROPIC_API_KEY": "sk-ant-test"},
	}

	// Regular DaemonEnv must never expose LLM provider secrets.
	regular := c.DaemonEnv()
	if _, leaked := regular["ANTHROPIC_API_KEY"]; leaked {
		t.Fatal("regular DaemonEnv must not contain provider API keys")
	}

	env := c.StandaloneDaemonEnv()
	checks := map[string]string{
		KeyHome:             c.Home,
		KeyHTTPPort:         "48080",
		KeyDaemonURL:        "http://127.0.0.1:48080",
		KeyModel:            "anthropic:claude-haiku-4-5",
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

	c.Model = ""
	c.DaemonURL = ""
	trimmed := c.StandaloneDaemonEnv()
	for _, omitted := range []string{KeyModel, KeyDaemonURL} {
		if _, exists := trimmed[omitted]; exists {
			t.Fatalf("StandaloneDaemonEnv should omit empty %s", omitted)
		}
	}
}

func TestRetiredNodeKeysAreNotRecognized(t *testing.T) {
	for _, key := range []string{"CODEBERG_WEB_RUNTIME", "CODEBERG_EXECUTION_IDLE_MS", "CODEBERG_NODE_BIN", "CODEBERG_EXECUTION_SCRIPT", "CODEBERG_AGENT_WORKER"} {
		if IsKnownKey(key) {
			t.Fatalf("retired key %s must not be recognized", key)
		}
	}
}
