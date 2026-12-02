package main

import (
	"fmt"
	"os"
	"path/filepath"

	"codeberg.org/codeberg/launcher/internal/bootstrap"
	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/console"
	"codeberg.org/codeberg/launcher/internal/registry"
	"codeberg.org/codeberg/launcher/internal/run"
	"codeberg.org/codeberg/launcher/internal/update"
)

func cmdRun(args []string) error {
	o, err := parseShared("run", args)
	if err != nil {
		return err
	}

	c, err := config.Load(*o)
	if err != nil {
		return err
	}

	term := console.New(os.Stderr, console.Interactive(os.Stderr) && !c.Verbose)
	fmt.Fprintf(term, "Codeberg %s\n\n", version)
	writeStarterFiles(c)

	if err := selectEmbedding(c, o); err != nil {
		return err
	}
	if err := c.ValidateForRun(); err != nil {
		return err
	}

	_, prebuilt := c.ResolveRoot()
	stopUpdateCheck := update.Start(version, prebuilt, term)
	defer stopUpdateCheck()

	if err := resolveRoots(c); err != nil {
		return err
	}
	if err := bootstrap.Ensure(c, false); err != nil {
		return err
	}

	return run.Run(c, term)
}

// writeStarterFiles creates template config files on first run so there is an
// obvious place to edit.
func writeStarterFiles(c *config.Config) {
	if created, _ := config.InitFile(c.ConfigPath); created {
		fmt.Fprintf(os.Stderr, "› wrote a starter config at %s\n", c.ConfigPath)
	}

	if created, _ := config.InitMcpFile(mcpConfigPath(c)); created {
		fmt.Fprintf(os.Stderr, "› wrote a starter MCP config at %s\n", mcpConfigPath(c))
	}
}

func mcpConfigPath(c *config.Config) string {
	return filepath.Join(c.Home, "mcp.json")
}

// resolveRoots fills c.Roots with the directories given by --root. Without
// one, projects come from the browser catalog instead.
func resolveRoots(c *config.Config) error {
	if c.Root == "" {
		return nil
	}

	roots, err := registry.Resolve(config.RootPaths(c.Root))
	if err != nil {
		return err
	}

	c.Roots = roots
	return nil
}
