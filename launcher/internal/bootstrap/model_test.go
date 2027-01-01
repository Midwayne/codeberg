package bootstrap

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/deps"
	"codeberg.org/codeberg/launcher/internal/embedding"
)

func TestFetchONNXCommandHandlesWindowsAndUnix(t *testing.T) {
	root := filepath.Join("repo")
	dest := filepath.Join("home", "models", "jina")
	script := filepath.Join(root, "scripts", "fetch-model.sh")

	unixCmd, err := fetchONNXCommand("linux", root, dest, func(string) (string, error) {
		return "", errors.New("unused on unix")
	})
	if err != nil {
		t.Fatal(err)
	}

	if len(unixCmd.Args) != 2 || unixCmd.Args[0] != script || unixCmd.Args[1] != dest {
		t.Fatalf("unix args = %v; want [%q %q]", unixCmd.Args, script, dest)
	}

	winBashCmd, err := fetchONNXCommand("windows", root, dest, func(name string) (string, error) {
		if name == "bash" {
			return `C:\Git\bin\bash.exe`, nil
		}

		return "", errors.New("not found")
	})
	if err != nil {
		t.Fatal(err)
	}

	if len(winBashCmd.Args) != 3 || winBashCmd.Args[0] != `C:\Git\bin\bash.exe` || winBashCmd.Args[1] != script || winBashCmd.Args[2] != dest {
		t.Fatalf("windows bash args = %v", winBashCmd.Args)
	}

	_, err = fetchONNXCommand("windows", root, dest, func(string) (string, error) {
		return "", errors.New("not found")
	})
	if err == nil || !strings.Contains(err.Error(), "Windows") || !strings.Contains(err.Error(), dest) {
		t.Fatalf("expected actionable Windows error with dest path, got %v", err)
	}
}

func TestPrepareWorkerModelErrorsCleanlyWithoutPython(t *testing.T) {
	t.Setenv("PATH", t.TempDir())

	c := &config.Config{
		Home:         t.TempDir(),
		Embedding:    embedding.Gemma,
		EmbedBackend: "sentence-transformers",
		EmbedModel:   filepath.Join(t.TempDir(), "modules.json"),
	}

	err := prepareWorkerModel(c, t.TempDir())
	if err == nil || !strings.Contains(err.Error(), "python3 or python not found") {
		t.Fatalf("expected missing python error, got %v", err)
	}
}

func TestModelReadyChecksCrossPlatformVenvPython(t *testing.T) {
	home := t.TempDir()
	model, err := embedding.Lookup(embedding.Gemma)
	if err != nil {
		t.Fatal(err)
	}

	modelFile := model.Path(home)
	tokenizer := filepath.Join(filepath.Dir(modelFile), "tokenizer.json")
	venvPy := deps.VenvPython(model.VenvPath(home))

	for _, path := range []string{modelFile, tokenizer} {
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}

		if err := os.WriteFile(path, []byte("ok"), 0o600); err != nil {
			t.Fatal(err)
		}
	}

	c := &config.Config{
		Home:         home,
		Embedding:    embedding.Gemma,
		EmbedBackend: model.Backend,
		EmbedModel:   modelFile,
	}

	if modelReady(c) {
		t.Fatal("modelReady should be false when venv python is missing")
	}

	if err := os.MkdirAll(filepath.Dir(venvPy), 0o755); err != nil {
		t.Fatal(err)
	}

	if err := os.WriteFile(venvPy, []byte("ok"), 0o755); err != nil {
		t.Fatal(err)
	}

	if !modelReady(c) {
		t.Fatal("modelReady should be true once model, tokenizer, and venv python exist")
	}
}
