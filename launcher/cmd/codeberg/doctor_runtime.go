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
		reportPrebuiltNode(c)
	} else {
		reportToolchains()
	}

	writeWebRuntimeReport(os.Stdout, c)
}

func reportPrebuiltNode(c *config.Config) {
	fmt.Println("Prebuilt runtime (build tools are not required):")
	node, err := c.NodeBinary()
	if err != nil {
		fmt.Println("  ✘ Node runtime missing — reinstall the release")
	} else if err := deps.CheckNode(node); err != nil {
		fmt.Printf("  ✘ %v\n", err)
	} else {
		fmt.Printf("  ✓ node %s\n", node)
	}
}

func reportToolchains() {
	fmt.Println("Toolchains:")
	for _, tool := range []string{"go", "node", "npm", "make", "cargo", "git"} {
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

	mode, ok := config.NormalizeWebRuntime(c.WebRuntime)
	switch {
	case !ok:
		fmt.Fprintf(w, "  ✘ %s=%q (invalid — use node, rust, or standalone)\n", config.KeyWebRuntime, c.WebRuntime)
	case c.WebRuntime != "" && c.WebRuntime != mode:
		fmt.Fprintf(w, "  ✓ %s=%s (normalized to %s)\n", config.KeyWebRuntime, c.WebRuntime, mode)
	default:
		fmt.Fprintf(w, "  ✓ %s=%s\n", config.KeyWebRuntime, mode)
	}

	if c.ExecutionIdleMS != "" {
		fmt.Fprintf(w, "  • %s=%s\n", config.KeyExecutionIdleMS, c.ExecutionIdleMS)
	}

	root, _ := c.ResolveRoot()
	if root == "" {
		return
	}

	artifacts := c.BackendArtifacts(root)
	writeStandaloneArtifacts(w, mode == "standalone", artifacts, run.ProbeWebRuntime(artifacts))
}

func writeStandaloneArtifacts(w io.Writer, required bool, artifacts config.Artifacts, status run.WebRuntimeStatus) {
	mark := "•"
	if required {
		mark = "✘"
	}

	switch {
	case !status.DaemonPresent:
		fmt.Fprintf(w, "  ✘ codeberg-d missing (%s) — run `codeberg build`\n", artifacts.DaemonBin)
	case status.DaemonStandalone:
		fmt.Fprintln(w, "  ✓ codeberg-d advertises web_standalone")
	default:
		fmt.Fprintf(w, "  %s codeberg-d does not advertise web_standalone (update or set %s=node)\n",
			mark, config.KeyWebRuntime)
	}

	switch {
	case status.ExecutionValid:
		fmt.Fprintf(w, "  ✓ execution worker ready (%s)\n", artifacts.ExecutionScript)
	case status.ExecutionPresent:
		fmt.Fprintf(w, "  %s execution worker manifest mismatch (%s) — rebuild agent or set %s=node\n",
			mark, artifacts.ExecutionScript, config.KeyWebRuntime)
	default:
		fmt.Fprintf(w, "  %s execution worker missing (%s) — run `codeberg build`\n",
			mark, artifacts.ExecutionScript)
	}
}
