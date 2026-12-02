package main

import (
	"flag"
	"fmt"

	"codeberg.org/codeberg/launcher/internal/cleanindex"
	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/uninstall"
)

func cmdCleanIndex(args []string) error {
	fs := flag.NewFlagSet("clean-index", flag.ContinueOnError)
	var home, cfg string
	var dryRun, yes bool
	fs.StringVar(&home, "home", "", "managed home dir (default ~/.codeberg)")
	fs.StringVar(&cfg, "config", "", "config file path (default <home>/config)")
	fs.BoolVar(&dryRun, "dry-run", false, "list what would be removed, delete nothing")
	fs.BoolVar(&yes, "yes", false, "assume yes (non-interactive)")
	fs.BoolVar(&yes, "y", false, "alias for --yes")
	fs.Usage = func() {
		fmt.Fprint(fs.Output(), "Usage: codeberg clean-index [--dry-run] [--yes]\n\n"+
			"Removes cached per-directory vector index files under the index dir to\n"+
			"reclaim space. Prunes all sets (the active repo re-embeds next run).\n")
	}
	if err := fs.Parse(args); err != nil {
		return err
	}
	c, err := config.Load(config.Overrides{Home: home, ConfigFile: cfg})
	if err != nil {
		return err
	}
	return cleanindex.Run(c, cleanindex.Options{DryRun: dryRun, AssumeYes: yes})
}

func cmdUninstall(args []string) error {
	fs := flag.NewFlagSet("uninstall", flag.ContinueOnError)
	var home string
	var yes, removeONNX bool
	fs.StringVar(&home, "home", "", "managed home dir (default ~/.codeberg)")
	fs.BoolVar(&yes, "yes", false, "assume yes for the launcher's own assets (non-interactive)")
	fs.BoolVar(&yes, "y", false, "alias for --yes")
	fs.BoolVar(&removeONNX, "remove-system-onnx", false, "also remove the shared system ONNX runtime (brew)")
	fs.Usage = func() {
		fmt.Fprint(fs.Output(), "Usage: codeberg uninstall [--home DIR] [--yes] [--remove-system-onnx]\n\n"+
			"Removes the `codeberg` command from PATH, then asks before deleting the\n"+
			"embedding model/ONNX weights and launcher data. The shared system ONNX\n"+
			"runtime is only removed on an interactive yes or with --remove-system-onnx\n"+
			"(--yes does not cover it).\n")
	}
	if err := fs.Parse(args); err != nil {
		return err
	}
	c, err := config.Load(config.Overrides{Home: home})
	if err != nil {
		return err
	}
	return uninstall.Run(c, uninstall.Options{AssumeYes: yes, RemoveSystemONNX: removeONNX})
}
