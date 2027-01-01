package main

import (
	"fmt"
	"io"
	"os"
	"os/exec"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/deps"
	"codeberg.org/codeberg/launcher/internal/run"
)

func reportRuntime(c *config.Config) {
	if _, prebuilt := c.ResolveRoot(); prebuilt {
		fmt.Println("Prebuilt runtime (build tools and Node.js are not required)")
	} else {
		reportToolchains()
	}

	writeWebRuntimeReport(os.Stdout, c)
}

func reportToolchains() {
	fmt.Println("Toolchains:")
	for _, tool := range []string{"go", "make", "cargo", "git"} {
		if path, err := exec.LookPath(tool); err == nil {
			fmt.Printf("  ✓ %-12s %s\n", tool, path)
		} else {
			fmt.Printf("  ✘ %-12s not found — `codeberg build` auto-installs it (brew/apt)\n", tool)
		}
	}

	if deps.OnnxPresent() {
		fmt.Println("  ✓ onnxruntime installed (vector embeddings available)")
	} else {
		fmt.Println("  • onnxruntime not found — needed only for ONNX embedding models")
	}
}

func writeWebRuntimeReport(w io.Writer, c *config.Config) {
	fmt.Fprintln(w, "\nWeb runtime:")

	root, _ := c.ResolveRoot()
	if root == "" {
		return
	}

	artifacts := c.BackendArtifacts(root)
	status := run.ProbeWebRuntime(artifacts)
	writeStandaloneStatus(w, artifacts, status)
}

func writeStandaloneStatus(w io.Writer, artifacts config.Artifacts, status run.WebRuntimeStatus) {
	switch {
	case !status.DaemonPresent:
		fmt.Fprintf(w, "  ✘ codeberg-d missing (%s) — run `codeberg build`\n", artifacts.DaemonBin)
	case status.DaemonStandalone:
		fmt.Fprintln(w, "  ✓ codeberg-d advertises web_standalone")
	default:
		fmt.Fprintln(w, "  ✘ codeberg-d does not advertise web_standalone — run `codeberg build` or update")
	}
}
