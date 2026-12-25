package bootstrap

import (
	"context"
	"encoding/json"
	"errors"
	"os"
	"os/exec"
	"time"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/deps"
)

func needsONNXBuild(c *config.Config, indexer string) bool {
	if !c.Vector || c.EmbedBackend != "onnx" {
		return false
	}

	root, _ := c.ResolveRoot()
	return !indexerHasONNX(indexer, deps.OnnxLibrary(root))
}

// Query the binary directly because an older executable may still be
// present after a failed rebuild or a change to installed native libraries.
// The probe loads ONNX Runtime from the library the daemon will be given.
func indexerHasONNX(indexer, library string) bool {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	probe := exec.CommandContext(ctx, indexer, "--capabilities")
	if library != "" {
		probe.Env = append(os.Environ(), "ORT_DYLIB_PATH="+library)
	}

	output, err := probe.Output()
	if err != nil {
		return false
	}

	var capabilities struct {
		ONNX bool `json:"onnx"`
	}

	return json.Unmarshal(output, &capabilities) == nil && capabilities.ONNX
}

func ensureONNX(c *config.Config, indexer string, force bool) error {
	if !needsONNXBuild(c, indexer) {
		return nil
	}

	err := errors.New("the rebuilt indexer has no usable ONNX support; install ONNX Runtime " +
		"(brew install onnxruntime on macOS, or export ONNXRUNTIME_ROOT to its installation prefix), " +
		"then retry with codeberg build --vector --embedding jina-onnx")

	return embeddingSetupResult(c, force, err)
}
