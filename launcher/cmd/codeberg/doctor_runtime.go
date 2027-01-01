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
		writeToolchains(os.Stdout)
	}

	writeWebRuntimeReport(os.Stdout, c)
}

func writeToolchains(w io.Writer) {
	fmt.Fprintln(w, "Toolchains:")
	for _, tool := range []string{"go", "make", "cargo", "git"} {
		if path, err := exec.LookPath(tool); err == nil {
			fmt.Fprintf(w, "  ✓ %-12s %s\n", tool, path)
		} else {
			fmt.Fprintf(w, "  ✘ %-12s not found — `codeberg build` auto-installs it (brew/apt)\n", tool)
		}
	}

	if path, err := exec.LookPath("npm"); err == nil {
		fmt.Fprintf(w, "  ✓ %-12s %s (build-time only for web-ui/dist)\n", "npm", path)
	} else {
		fmt.Fprintf(w, "  • %-12s not found — needed at build time only to compile web-ui/dist (Node.js >=22)\n", "npm")
	}

	if deps.OnnxPresent() {
		fmt.Fprintln(w, "  ✓ onnxruntime installed (vector embeddings available)")
	} else {
		fmt.Fprintln(w, "  • onnxruntime not found — needed only for ONNX embedding models")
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
