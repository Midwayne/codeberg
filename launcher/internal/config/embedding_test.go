package config

import (
	"os"
	"path/filepath"
	"runtime"
	"testing"

	"codeberg.org/codeberg/launcher/internal/deps"
)

func TestEmbeddingGemmaWorkerEnvironmentAndIndex(t *testing.T) {
	home, dist := t.TempDir(), t.TempDir()
	writeArtifacts(t, dist)
	c, err := Load(Overrides{
		Home: home, Dist: dist, ConfigFile: filepath.Join(home, "config"),
		Embedding: "embeddinggemma-2", IndexPath: filepath.Join(home, "custom.usearch"),
	})
	if err != nil {
		t.Fatal(err)
	}

	env := c.DaemonEnv()
	for key, want := range map[string]string{
		KeyEmbedBackend:      "sentence-transformers",
		KeyEmbedModel:        filepath.Join(home, "models", "embeddinggemma-2"),
		KeyIndexPath:         filepath.Join(home, "custom.usearch.embeddinggemma-2"),
		"CBERG_EMBED_WORKER": filepath.Join(dist, "scripts", "embedding_worker.py"),
		"CBERG_EMBED_PYTHON": deps.VenvPython(filepath.Join(home, "embeddinggemma-venv")),
	} {
		if env[key] != want {
			t.Errorf("%s = %q, want %q", key, env[key], want)
		}
	}
}

func TestGemmaMLXWorkerEnvironment(t *testing.T) {
	if runtime.GOOS != "darwin" || runtime.GOARCH != "arm64" {
		t.Skip("Gemma MLX requires Apple Silicon")
	}

	home := t.TempDir()
	c, err := Load(Overrides{
		Home: home, ConfigFile: filepath.Join(home, "config"),
		Embedding: "embeddinggemma-2-fp32-mlx",
	})
	if err != nil {
		t.Fatal(err)
	}

	env := c.DaemonEnv()
	if env[KeyEmbedBackend] != "gemma-mlx" || env[KeyEmbedModel] != filepath.Dir(c.EmbedModel) {
		t.Fatalf("unexpected worker settings: %+v", env)
	}
	if env["CBERG_EMBED_PYTHON"] != filepath.Join(home, "embeddinggemma-mlx-venv", "bin", "python") {
		t.Fatal("MLX runtime not forwarded")
	}
}

func TestBackendOnlySettings(t *testing.T) {
	home, dist := t.TempDir(), t.TempDir()
	writeArtifacts(t, dist)
	path := filepath.Join(home, "config")
	if err := os.WriteFile(path, []byte("CBERG_INDEX_BACKEND=qdrant\nCBERG_VECTORDB_API_KEY=fixture\n"), 0600); err != nil {
		t.Fatal(err)
	}
	lib := filepath.Join(dist, "lib", "libonnxruntime.so")
	if err := os.MkdirAll(filepath.Dir(lib), 0755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(lib, nil, 0600); err != nil {
		t.Fatal(err)
	}
	t.Setenv("ORT_DYLIB_PATH", "")
	c, err := Load(Overrides{Home: home, Dist: dist, ConfigFile: path, Embedding: "jina-onnx"})
	if err != nil {
		t.Fatal(err)
	}
	c.Vector = true
	env := c.DaemonEnv()
	if env["ORT_DYLIB_PATH"] != lib || env["CBERG_INDEX_BACKEND"] != "qdrant" || env["CBERG_VECTORDB_API_KEY"] != "fixture" {
		t.Fatal("missing backend configuration")
	}
	if c.AgentEnv()["CBERG_VECTORDB_API_KEY"] != "" {
		t.Fatal("database credentials in agent overlay")
	}
}

func TestIndexSettingsWithoutVectors(t *testing.T) {
	c := Config{Home: t.TempDir(), BackendEnv: map[string]string{
		"CBERG_GRAPH": "false", "CBERG_MAX_FILE_BYTES": "32768",
		"CBERG_VECTORDB_API_KEY": "fixture",
	}}
	e := c.DaemonEnv()
	if e["CBERG_GRAPH"] != "false" || e["CBERG_MAX_FILE_BYTES"] != "32768" || e["CBERG_VECTORDB_API_KEY"] != "" {
		t.Fatal("chunk-only mode must retain scan settings and omit vector credentials")
	}
}
