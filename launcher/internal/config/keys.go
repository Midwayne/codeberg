package config

import (
	"maps"
	"slices"
	"strconv"
)

var backendKeys = []string{"CBERG_GRAPH", "CBERG_MAX_FILE_BYTES", "CBERG_INDEX_BACKEND", "CBERG_INDEX_QUANT", "CBERG_VECTORDB_URL", "CBERG_VECTORDB_API_KEY", "CBERG_POSTGRES_URL", "CBERG_EMBED_BATCH", "CBERG_EMBED_COREML", "CBERG_EMBED_THREADS", "CBERG_EMBED_IDLE_SECONDS", "CBERG_EMBED_TIMEOUT_MS", "ORT_DYLIB_PATH"}

// settings maps every canonical key to its resolved value (after all layers).
// It is the single list of keys the launcher reads besides passthroughKeys.
func (c *Config) settings() map[string]string {
	return map[string]string{
		KeyModel:           c.Model,
		KeyDaemonURL:       c.DaemonURL,
		KeyHTTPPort:        c.HTTPPort,
		KeyEmbedModel:      c.EmbedModel,
		KeyEmbedding:       c.Embedding,
		KeyIndexPath:       c.IndexPath,
		KeyPollMS:          c.PollMS,
		KeyGitPullSec:      c.GitPullSec,
		KeyGitDir:          c.GitDir,
		KeyVector:          strconv.FormatBool(c.Vector),
		KeyNoIndex:         strconv.FormatBool(c.NoIndex),
		KeyVerbose:         strconv.FormatBool(c.Verbose),
		KeyWebRuntime:      c.WebRuntime,
		KeyWebPort:         c.WebPort,
		KeyExecutionIdleMS: c.ExecutionIdleMS,
		KeyWebUse:          strconv.FormatBool(c.WebUse),
		KeyLearningUse:     strconv.FormatBool(c.LearningUse),
		KeySearxngURL:      c.SearxngURL,
		KeySearxngPort:     c.SearxngPort,
		KeyHome:            c.Home,
		KeyRepo:            c.Repo,
		KeyDist:            c.Dist,
		KeyMcpUse:          strconv.FormatBool(c.McpUse),
		KeyMcpConfig:       c.McpConfig,
		KeyDbmcpUse:        strconv.FormatBool(c.DbmcpUse),
		KeyDbmcpSpec:       c.DbmcpSpec,
		KeyDbmcpBin:        c.DbmcpBin,
		KeyScriptUse:       strconv.FormatBool(c.ScriptUse),
		KeyScriptPython:    c.ScriptPython,
		KeyScriptMcp:       c.ScriptMcp,
	}
}

// KnownKeys are the keys the launcher understands (canonical config + provider
// pass-through). Used to warn on probable typos in `config set`.
func KnownKeys() []string {
	keys := slices.AppendSeq(slices.Clone(passthroughKeys), maps.Keys((&Config{}).settings()))
	keys = append(keys, backendKeys...)
	slices.Sort(keys)

	return keys
}

// IsKnownKey reports whether key is one the launcher reads.
func IsKnownKey(key string) bool {
	return slices.Contains(KnownKeys(), key)
}

// Get returns the resolved value for a recognized key (after all layers), and
// whether the key is recognized. Useful for `config get`.
func (c *Config) Get(key string) (string, bool) {
	if v, ok := c.settings()[key]; ok {
		return v, true
	}

	if v, ok := c.BackendEnv[key]; ok {
		return v, true
	}
	if v, ok := c.Passthrough[key]; ok {
		return v, true
	}

	// A recognized pass-through key that is unset.
	return "", IsKnownKey(key)
}
