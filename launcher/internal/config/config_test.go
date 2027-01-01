package config

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"codeberg.org/codeberg/launcher/internal/embedding"
	"codeberg.org/codeberg/launcher/internal/registry"
)

func TestRemovedRootSettingIsIgnored(t *testing.T) {
	home := t.TempDir()
	path := filepath.Join(home, "config")
	if err := os.WriteFile(path, []byte("CODEBERG_ROOT=/missing/saved/root\n"), 0600); err != nil {
		t.Fatal(err)
	}

	t.Setenv("CODEBERG_ROOT", "/missing/environment/root")
	c, err := Load(Overrides{Home: home, ConfigFile: path})
	if err != nil {
		t.Fatal(err)
	}

	if c.Root != "" || IsKnownKey("CODEBERG_ROOT") {
		t.Fatalf("removed startup setting must not select a project: %q", c.Root)
	}

	if _, known := c.Get("CODEBERG_ROOT"); known {
		t.Fatal("removed startup setting must not be exposed by config get")
	}
}

// writeArtifacts lays out a minimal dist/checkout tree under root so ResolveRoot
// sees the required daemon binary and web UI index.
func writeArtifacts(t *testing.T, root string) {
	t.Helper()

	a := LocateArtifacts(root)
	index := filepath.Join(a.WebUIDir, "index.html")
	for _, p := range []string{a.DaemonBin, index} {
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}

		if err := os.WriteFile(p, []byte("x"), 0o755); err != nil {
			t.Fatal(err)
		}
	}
}

func TestResolveRootPrefersPopulatedDist(t *testing.T) {
	dist := t.TempDir()
	writeArtifacts(t, dist)

	c := &Config{Dist: dist, Repo: "/some/checkout"}
	root, prebuilt := c.ResolveRoot()
	if !prebuilt || root != dist {
		t.Fatalf("ResolveRoot() = (%q, %v); want (%q, true)", root, prebuilt, dist)
	}
}

func TestResolveRootFallsBackToRepoWhenDistIncomplete(t *testing.T) {
	dist := t.TempDir() // exists but empty -> not a usable dist
	c := &Config{Dist: dist, Repo: "/some/checkout"}
	root, prebuilt := c.ResolveRoot()
	if prebuilt || root != "/some/checkout" {
		t.Fatalf("ResolveRoot() = (%q, %v); want (\"/some/checkout\", false)", root, prebuilt)
	}
}

func TestLearningToggle(t *testing.T) {
	home := t.TempDir()
	c, err := Load(Overrides{Home: home})
	if err != nil {
		t.Fatal(err)
	}
	if !c.LearningUse || c.AgentEnv()[KeyLearningUse] != "true" {
		t.Fatal("learning should default on")
	}
	t.Setenv(KeyLearningUse, "false")
	c, err = Load(Overrides{Home: home})
	if err != nil {
		t.Fatal(err)
	}
	if c.LearningUse || c.AgentEnv()[KeyLearningUse] != "false" {
		t.Fatal("learning must be disabled in agent env")
	}
	if got, ok := c.Get(KeyLearningUse); !ok || got != "false" {
		t.Fatalf("config get = %q, %t", got, ok)
	}
}

func TestDaemonEnvRoots(t *testing.T) {
	c := &Config{
		Root:     "/one",
		HTTPPort: "48080",
		Roots:    []registry.Entry{{Key: "alpha", Root: "/one"}, {Key: "beta", Root: "/two"}},
	}
	e := c.DaemonEnv()
	if got, want := e[KeyRoots], "alpha\t/one\nbeta\t/two"; got != want {
		t.Fatalf("roots env: got %q want %q", got, want)
	}
	if _, ok := e["CODEBERG_ROOT"]; ok {
		t.Fatal("several roots must not pin a single CODEBERG_ROOT")
	}

	c.Roots = c.Roots[:1]
	e = c.DaemonEnv()
	if _, ok := e["CODEBERG_ROOT"]; ok {
		t.Fatal("single-root mode must use only keyed records")
	}
	if e[KeyRoots] != "alpha\t/one" {
		t.Fatalf("single-root mode should still send the keyed record, got %q", e[KeyRoots])
	}
}

func TestDaemonEnvUsesMLXModelDirectory(t *testing.T) {
	modelDir := filepath.Join(t.TempDir(), "qwen3-fp16-mlx")
	c := &Config{
		Vector:       true,
		EmbedBackend: "mlx",
		EmbedModel:   filepath.Join(modelDir, "model.safetensors"),
	}
	if got := c.DaemonEnv()[KeyEmbedModel]; got != modelDir {
		t.Fatalf("MLX model path = %q, want directory %q", got, modelDir)
	}
}

func TestNoIndexForcesVectorOff(t *testing.T) {
	home := t.TempDir()
	on := true
	c, err := Load(Overrides{Home: home, ConfigFile: filepath.Join(home, "config"), NoIndex: &on})
	if err != nil {
		t.Fatal(err)
	}
	if !c.NoIndex {
		t.Fatal("NoIndex not set")
	}
	if c.Vector {
		t.Fatal("--no-index must disable vector indexing for the run")
	}
}

func TestVerboseResolvesFromFlagThenSettings(t *testing.T) {
	home := t.TempDir()
	cfg := filepath.Join(home, "config")

	c, err := Load(Overrides{Home: home, ConfigFile: cfg})
	if err != nil {
		t.Fatal(err)
	}
	if c.Verbose {
		t.Fatal("startup output must be quiet by default")
	}

	t.Setenv(KeyVerbose, "true")

	c, err = Load(Overrides{Home: home, ConfigFile: cfg})
	if err != nil {
		t.Fatal(err)
	}
	if !c.Verbose {
		t.Fatal("CODEBERG_VERBOSE=true did not enable verbose startup")
	}
	if v, ok := c.Get(KeyVerbose); !ok || v != "true" || !IsKnownKey(KeyVerbose) {
		t.Fatalf("Get(%s) = %q, %v", KeyVerbose, v, ok)
	}

	off := false

	c, err = Load(Overrides{Home: home, ConfigFile: cfg, Verbose: &off})
	if err != nil {
		t.Fatal(err)
	}
	if c.Verbose {
		t.Fatal("the flag must take precedence over the environment")
	}
}

func TestValidateForRunRejectsEmptyRootList(t *testing.T) {
	dist := t.TempDir()
	writeArtifacts(t, dist)
	c := &Config{Dist: dist, Model: "anthropic:claude", Root: ",,"}
	if err := c.ValidateForRun(); err == nil {
		t.Fatal("malformed --root must be rejected")
	}
}

func TestValidateForRunRejectsInvalidPathInList(t *testing.T) {
	dist := t.TempDir()
	writeArtifacts(t, dist)
	good := t.TempDir()
	c := &Config{Dist: dist, Model: "anthropic:claude", Root: good + ",/definitely/not/a/dir"}
	if err := c.ValidateForRun(); err == nil {
		t.Fatal("invalid path in comma-separated --root must be rejected")
	}
}

func TestInitFileWritesEmbeddedExample(t *testing.T) {
	path := filepath.Join(t.TempDir(), "config")
	created, err := InitFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if !created {
		t.Fatal("InitFile should create a new file")
	}
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	body := string(data)
	for _, want := range []string{
		"CODEBERG_MODEL=",
		"config.example",
	} {
		if !strings.Contains(body, want) {
			t.Fatalf("init template missing %q", want)
		}
	}
	if strings.Contains(body, "CODEBERG_HEALTH_TIMEOUT") {
		t.Fatal("init template should be minimal, not the full config.example")
	}
	again, err := InitFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if again {
		t.Fatal("InitFile must not overwrite an existing file")
	}
}

func TestEmbeddingSelectionIsolatesExistingIndex(t *testing.T) {
	home := t.TempDir()
	legacy, err := Load(Overrides{Home: home, ConfigFile: filepath.Join(home, "config")})
	if err != nil {
		t.Fatal(err)
	}
	chosen, err := Load(Overrides{Home: home, ConfigFile: filepath.Join(home, "config"), Embedding: embedding.Llama})
	if err != nil {
		t.Fatal(err)
	}
	if legacy.IndexPath == chosen.IndexPath || legacy.EmbedModel == chosen.EmbedModel {
		t.Fatal("selecting Qwen must preserve the existing Jina index and model")
	}
	if chosen.EmbedBackend != "llama" || chosen.DaemonEnv()[KeyEmbedBackend] != "llama" {
		t.Fatalf("backend not forwarded: %+v", chosen)
	}
	custom := filepath.Join(home, "custom.usearch")
	chosen, err = Load(Overrides{Home: home, ConfigFile: filepath.Join(home, "config"), Embedding: embedding.Llama, IndexPath: custom})
	if err != nil {
		t.Fatal(err)
	}
	if chosen.IndexPath == custom {
		t.Fatal("explicit index base must be namespaced too")
	}
}

func TestLaunchWithoutRootOrRepoEnvironment(t *testing.T) {
	for _, key := range []string{"CODEBERG_ROOT", KeyRepo, KeyDist} {
		t.Setenv(key, "")
	}

	home := t.TempDir()
	if _, err := InitFile(filepath.Join(home, "config")); err != nil {
		t.Fatal(err)
	}

	c, err := Load(Overrides{Home: home})
	if err != nil {
		t.Fatal(err)
	}

	if c.Repo == "" || c.Root != "" {
		t.Fatalf("checkout should be discovered without selecting a project: repo=%q root=%q", c.Repo, c.Root)
	}

	if err := c.ValidateForRun(); err != nil {
		t.Fatalf("launch without project environment: %v", err)
	}
}

func TestPrebuiltLaunchWithoutRootOrSourceCheckout(t *testing.T) {
	dist := t.TempDir()
	writeArtifacts(t, dist)

	c := &Config{Dist: dist, Model: "anthropic:claude"}
	if err := c.ValidateForRun(); err != nil {
		t.Fatalf("installed app must not require a source checkout or project: %v", err)
	}
}

func TestLaunchBeforeModelSetup(t *testing.T) {
	dist := t.TempDir()
	writeArtifacts(t, dist)

	c := &Config{Dist: dist, Home: t.TempDir()}
	if err := c.ValidateForRun(); err != nil {
		t.Fatalf("users must be able to read setup docs before configuring a model: %v", err)
	}
}
