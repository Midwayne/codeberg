package workspace

import (
	"errors"
	"fmt"
	"os"
	"strings"

	"codeberg.org/codeberg/daemon/internal/domain"
)

const (
	defaultMaxMatches = 200
	defaultMaxFiles   = 500
	defaultMaxBytes   = 64 * 1024
	scanBufInit       = 64 * 1024
	scanBufMax        = 4 * 1024 * 1024
	matchFields       = 3
	grepMaxColumns    = 512
	maxRawBytes       = 4 * 1024 * 1024
	defaultTreeDepth  = 3
	maxTreeEntries    = 2000
)

var (
	ErrNotFound = errors.New("codeberg: not found")
	ErrEscape   = errors.New("codeberg: path escapes repo root")
	errStopWalk = errors.New("stop walk")
)

// RepoInfo is one repository the workspace serves.
type RepoInfo = domain.Repo

type Workspace struct {
	repos      []RepoInfo
	byKey      map[string]string
	defaultKey string
	maxMatches int
	maxFiles   int
	maxBytes   int
	nested     map[string][]string
}

// New builds a workspace over one or more repos. defaultKey names the repo
// used when a tool omits `repo` — the single root's key in single-repo mode,
// or "" with several roots, where every call must name its repo.
func New(repos []RepoInfo, defaultKey string) *Workspace {
	byKey := make(map[string]string, len(repos))

	for _, r := range repos {
		byKey[r.Key] = r.Root
	}
	return &Workspace{
		repos:      repos,
		byKey:      byKey,
		defaultKey: defaultKey,
		maxMatches: defaultMaxMatches,
		maxFiles:   defaultMaxFiles,
		maxBytes:   defaultMaxBytes,
		nested:     nestedRoots(repos),
	}
}

// Repos lists the served repositories in configuration order.
func (w *Workspace) Repos() []RepoInfo {
	out := make([]RepoInfo, len(w.repos))
	copy(out, w.repos)
	return out
}

// ResolveRepo canonicalizes an explicitly selected repository key.
func (w *Workspace) ResolveRepo(repo string) (string, error) {
	return w.resolveKey(repo)
}

// resolveKey canonicalizes a tool's `repo` argument. "" (and the legacy alias
// "root") means the default repo; with several roots there is no default, so the
// error lists what is available. The returned key is what results should carry.
func (w *Workspace) resolveKey(repo string) (string, error) {
	if repo == "" || repo == "root" {
		if w.defaultKey == "" {
			return "", fmt.Errorf("%w: repo required (available: %s)", ErrNotFound, strings.Join(w.keys(), ", "))
		}
		return w.defaultKey, nil
	}

	if _, ok := w.byKey[repo]; !ok {
		return "", fmt.Errorf("%w: unknown repo %q (available: %s)", ErrNotFound, repo, strings.Join(w.keys(), ", "))
	}
	return repo, nil
}

func (w *Workspace) keys() []string {
	keys := make([]string, len(w.repos))

	for i, r := range w.repos {
		keys[i] = r.Key
	}
	return keys
}

func (w *Workspace) rootFor(repo string) (string, error) {
	key, err := w.resolveKey(repo)
	if err != nil {
		return "", err
	}
	return w.byKey[key], nil
}

// resolvePath returns the absolute path of a repo-relative path, rejecting
// paths that leave the repository root.
func (w *Workspace) resolvePath(repo, path string) (string, error) {
	root, err := w.rootFor(repo)
	if err != nil {
		return "", err
	}

	return resolve(root, path)
}

func (w *Workspace) RepoRoot(repo string) (string, error) {
	root, err := w.rootFor(repo)
	if err != nil {
		return "", err
	}

	if _, err := os.Stat(root); err != nil {
		return "", fmt.Errorf("%w: repo %q", ErrNotFound, repo)
	}
	return root, nil
}
