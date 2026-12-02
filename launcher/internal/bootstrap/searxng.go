package bootstrap

import (
	"context"
	"fmt"
	"os"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/deps"
	"codeberg.org/codeberg/launcher/internal/searxng"
)

// ensureSearxng updates the local SearXNG that backs web_search. A first
// install happens on demand, when web search is turned on in Settings → Tools
// (the run path installs it then), so a fresh setup never waits for it.
// `codeberg build` (force) updates an existing install synchronously, the
// explicit "set everything up" path. Always best-effort: problems are
// warnings, never fatal. Skipped when web use is off or an external SearXNG is
// configured.
func ensureSearxng(c *config.Config, force bool) {
	if !c.WebUse || c.SearxngURL != "" || !searxng.Installed(c.Home) {
		return
	}

	if !force {
		skip(c, "SearXNG (web search)")
		return
	}

	if err := deps.EnsurePython(os.Stderr); err != nil {
		fmt.Fprintf(os.Stderr, "⚠ %v\n  web_search disabled; fetch_url and code search still work.\n", err)
		return
	}

	step("updating SearXNG for web_search (managed Python venv)")
	if err := searxng.EnsureInstalled(context.Background(), c.Home, true, os.Stderr); err != nil {
		fmt.Fprintf(os.Stderr, "⚠ SearXNG update failed: %v\n"+
			"  web_search disabled; fetch_url and code search still work. "+
			"Retry with `codeberg build`, or set CODEBERG_WEB_USE=false to silence this.\n", err)
	}
}
