// Package config resolves the launcher's unified configuration from four
// layers, lowest precedence first: built-in defaults, the ~/.codeberg/config
// file, the process environment, and CLI flags. The result is split into
// daemon-scope and agent-scope environment overlays passed into codeberg-d.
//
// codeberg-d does not read a .env file itself — it reads environment
// variables — so the launcher is the single place that loads config and
// injects it into the child process.
package config

import "codeberg.org/codeberg/launcher/internal/registry"

// Canonical keys. These match the env var names codeberg-d reads, so a value
// works whether it is set in the config file, the environment, or (via the
// matching flag) on the command line.
const (
	KeyRoots        = "CODEBERG_ROOTS"                 // key\tpath records of every served repo (daemon scope)
	KeyNoIndex      = "CODEBERG_NO_INDEX"              // "true" => one-off run: build or reuse no vector index
	KeyVerbose      = "CODEBERG_VERBOSE"               // "true" => detailed startup output instead of a spinner
	KeyModel        = "CODEBERG_MODEL"                 // LLM provider:model
	KeyLearningUse  = "CODEBERG_LEARNING_USE"          // "false" => disable learning, feedback, and background extraction
	KeyDaemonURL    = "CODEBERG_DAEMON_URL"            // daemon base URL
	KeyHTTPPort     = "CODEBERG_HTTP_PORT"             // daemon listen port
	KeyEmbedModel   = "CBERG_MODEL"                    // embedding model path
	KeyEmbedding    = "CODEBERG_EMBEDDING_MODEL"       // registry selection (launcher scope)
	KeyEmbedBackend = "CBERG_EMBED_BACKEND"            // ONNX or external worker
	KeyIndexPath    = "CBERG_INDEX_PATH"               // vector index base path
	KeyPollMS       = "CBERG_POLL_MS"                  // watcher poll ms
	KeyGitPullSec   = "CODEBERG_GIT_PULL_INTERVAL_SEC" // periodic git pull
	KeyGitDir       = "CODEBERG_GIT_DIR"               // git dir for pull
	KeyVector       = "CODEBERG_VECTOR"                // "false" => chunk-only mode
	KeyHome         = "CODEBERG_HOME"                  // launcher managed dir
	KeyLogDir       = "CODEBERG_LOG_DIR"               // backend log directory
	KeyRepo         = "CODEBERG_REPO"                  // source checkout to build/run
	KeyDist         = "CODEBERG_DIST"                  // prebuilt artifact dir (installs)
	KeyWebPort      = "CODEBERG_WEB_PORT"              // web UI listen port
	KeyWebUse       = "CODEBERG_WEB_USE"               // "false" => disable web tools
	KeySearxngURL   = "CODEBERG_SEARXNG_URL"           // external SearXNG for web_search
	KeySearxngPort  = "CODEBERG_SEARXNG_PORT"          // preferred port for the managed SearXNG
	KeyMcpUse       = "CODEBERG_MCP_USE"               // "false" => disable MCP tools
	KeyMcpConfig    = "CODEBERG_MCP_CONFIG"            // extra mcp.json path(s), comma-separated
	KeyDbmcpUse     = "CODEBERG_DBMCP_USE"             // "true" => built-in multi-db MCP
	KeyDbmcpSpec    = "CODEBERG_DBMCP_SPEC"            // spec.yml path; default <home>/spec.yml
	KeyDbmcpBin     = "CODEBERG_DBMCP_BIN"             // dbmcp binary override
	KeyScriptUse    = "CODEBERG_SCRIPT_USE"            // "true" => run_script tool
	KeyScriptPython = "CODEBERG_SCRIPT_PYTHON"         // run_script interpreter override
	KeyScriptMcp    = "CODEBERG_SCRIPT_MCP"            // MCP servers run_script may call freely
)

// DefaultSearxngPort is the preferred listen port for the launcher-managed
// SearXNG (web_search backend). It groups with codeberg's other ports — the
// daemon's 48080 and the web UI's 48088 — and the launcher falls back to a free
// ephemeral port if it is taken.
const DefaultSearxngPort = "48089"

// DefaultWebPort is the browser UI listen port when none is configured: an
// uncommon high port — not the much-contended 3000 — sitting just past the
// daemon's 48080 so codeberg's two ports group together, and below the 49152+
// ephemeral range.
const DefaultWebPort = "48088"

// BuildDist is an optional compile-time default for the prebuilt artifact
// directory, injected by packagers via the linker:
//
//	go build -ldflags "-X codeberg.org/codeberg/launcher/internal/config.BuildDist=/opt/homebrew/.../libexec"
//
// A Homebrew/release build points it at the install prefix's payload so the
// installed `codeberg` runs without a source checkout or any build toolchain.
// Empty in a plain `go build` — the launcher then builds from the source tree.
var BuildDist string

// passthroughKeys are provider secrets copied straight through to the
// standalone daemon when present.
var passthroughKeys = []string{
	"ANTHROPIC_API_KEY",
	"OPENAI_API_KEY",
	"TYPESAFE_API_KEY",
	"OPENROUTER_API_KEY",
	"CLOUDFLARE_API_TOKEN",
	"GOOGLE_GENERATIVE_AI_API_KEY",
}

// Overrides carries values from the command line. Empty string means "not set
// on the CLI" and the lower layers decide. Vector is a tri-state via pointer.
type Overrides struct {
	Repo       string
	Dist       string
	Home       string
	ConfigFile string // explicit config path; "" => <home>/config

	Root       string
	Model      string
	DaemonURL  string
	HTTPPort   string
	EmbedModel string
	Embedding  string
	IndexPath  string
	Vector     *bool
	NoIndex    *bool // one-off run: build no vector index
	Verbose    *bool // detailed startup output (--verbose)
	WebPort    string
}

// Config is the fully-resolved configuration.
type Config struct {
	BackendEnv map[string]string
	Repo       string // source checkout to build from ("" when running prebuilt)
	Dist       string // prebuilt artifact dir ("" when building from source)
	Home       string

	Root         string
	NoIndex      bool             // one-off run: build no vector index
	Verbose      bool             // detailed startup output instead of a spinner
	Roots        []registry.Entry // the --root directories this run serves; filled by cmdRun
	Model        string
	DaemonURL    string
	HTTPPort     string
	EmbedModel   string
	Embedding    string // registry model id, empty for a custom ONNX path
	EmbedBackend string
	IndexPath    string
	PollMS       string
	GitPullSec   string
	GitDir       string
	Vector       bool
	WebPort      string // browser port
	WebUse       bool   // web tools (web_search + fetch_url) enabled
	LearningUse  bool   // learning storage, retrieval tools, and feedback enabled
	SearxngURL   string // external SearXNG instance; "" => launcher manages one
	SearxngPort  string // preferred port for the managed SearXNG
	McpUse       bool   // MCP tools from mcp.json enabled
	McpConfig    string // extra mcp.json path(s), comma-separated
	DbmcpUse     bool   // built-in multi-db MCP server enabled
	DbmcpSpec    string // explicit spec path; "" => <home>/spec.yml then spec.yaml
	DbmcpBin     string // explicit dbmcp binary; "" => <root>/build/dbmcp
	ScriptUse    bool   // run_script tool enabled
	ScriptPython string // run_script interpreter; "" => default python
	ScriptMcp    string // comma-separated MCP servers scripts may call without a read-only mark

	Passthrough map[string]string
	ConfigPath  string // the file we read (whether or not it existed)
}
