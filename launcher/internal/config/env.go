package config

import (
	"maps"
	"os"
	"path/filepath"
	"strconv"
	"strings"

	"codeberg.org/codeberg/launcher/internal/deps"
	"codeberg.org/codeberg/launcher/internal/embedding"
)

// DaemonEnv builds the environment overlay for codeberg-d.
func (c *Config) DaemonEnv() map[string]string {
	e := map[string]string{
		KeyHome:     c.Home,
		KeyHTTPPort: c.HTTPPort,
		KeyLogDir:   filepath.Join(c.Home, "logs"),
	}

	putIf(e, KeyRoots, c.rootRecords())
	if c.Vector {
		maps.Copy(e, c.BackendEnv)
		c.addEmbedding(e)
	} else {
		for _, key := range []string{"CBERG_GRAPH", "CBERG_MAX_FILE_BYTES"} {
			putIf(e, key, c.BackendEnv[key])
		}
	}

	putIf(e, KeyPollMS, c.PollMS)
	putIf(e, KeyGitPullSec, c.GitPullSec)
	putIf(e, KeyGitDir, c.GitDir)

	c.addVectorMode(e)
	c.addRuntimePath(e)
	return e
}

// addEmbedding tells the indexer which model to embed with and, for models
// that do not run on ONNX, which worker process to start.
func (c *Config) addEmbedding(e map[string]string) {
	// Python-backed models are a directory of weights, not a single file.
	embedModel := c.EmbedModel
	if c.usesPythonWorker() {
		embedModel = filepath.Dir(embedModel)
	}

	e[KeyEmbedModel] = embedModel
	e[KeyIndexPath] = c.IndexPath
	e[KeyEmbedBackend] = c.EmbedBackend

	if c.EmbedBackend == "onnx" {
		if e["ORT_DYLIB_PATH"] == "" {
			root, _ := c.ResolveRoot()
			putIf(e, "ORT_DYLIB_PATH", deps.OnnxLibrary(root))
		}
		return
	}

	root, _ := c.ResolveRoot()
	e["CBERG_EMBED_WORKER"] = filepath.Join(root, "scripts", "embedding_worker.py")

	if c.usesPythonWorker() {
		model, _ := embedding.Lookup(c.Embedding)
		e["CBERG_EMBED_PYTHON"] = filepath.Join(model.VenvPath(c.Home), "bin", "python")
	}

	putIf(e, "CBERG_LLAMA_SERVER", os.Getenv("CBERG_LLAMA_SERVER"))
}

func (c *Config) usesPythonWorker() bool {
	switch c.EmbedBackend {
	case "mlx", "gemma-mlx", "sentence-transformers":
		return true
	}

	return false
}

// AgentEnv builds the environment overlay for the Node agent.
func (c *Config) AgentEnv() map[string]string {
	e := map[string]string{
		KeyModel:     c.Model,
		KeyDaemonURL: c.DaemonURL,
		KeyLogDir:    filepath.Join(c.Home, "logs"),
	}

	// Include configured storage outside CODEBERG_HOME in resource accounting.
	if c.Vector {
		putIf(e, KeyEmbedModel, c.EmbedModel)
		putIf(e, KeyIndexPath, c.IndexPath)
	}

	// codeberg-web reads this for its local HTTP listener.
	putIf(e, KeyWebPort, c.WebPort)

	// Pass the master switch and optional external endpoint. The browser server
	// obtains managed endpoints via private control.
	e[KeyWebUse] = strconv.FormatBool(c.WebUse)
	e[KeyLearningUse] = strconv.FormatBool(c.LearningUse)
	putIf(e, KeySearxngURL, c.SearxngURL)

	e[KeyHome] = c.Home
	putIf(e, KeyRoots, c.rootRecords())
	c.addAgentTools(e)

	maps.Copy(e, c.Passthrough)

	c.addVectorMode(e)
	c.addRuntimePath(e)
	return e
}

// addAgentTools passes the optional tool switches the agent reads.
func (c *Config) addAgentTools(e map[string]string) {
	// MCP: the agent discovers mcp.json itself; home + indexed roots (set by
	// the caller) let it find ~/.codeberg/mcp.json and per-repo configs even
	// though the child cwd is the codeberg checkout/dist, not the indexed tree.
	e[KeyMcpUse] = strconv.FormatBool(c.McpUse)
	putIf(e, KeyMcpConfig, c.McpConfig)

	e[KeyDbmcpUse] = strconv.FormatBool(c.DbmcpUse)
	putIf(e, KeyDbmcpSpec, c.DbmcpSpec)
	if c.DbmcpUse {
		putIf(e, KeyDbmcpBin, c.DbmcpBinary())
	}

	e[KeyScriptUse] = strconv.FormatBool(c.ScriptUse)
	putIf(e, KeyScriptPython, c.ScriptPython)
	putIf(e, KeyScriptMcp, c.ScriptMcp)
}

// rootRecords encodes the served repos as newline-separated "key\tpath"
// records, the CODEBERG_ROOTS wire format. Empty when no roots are set.
func (c *Config) rootRecords() string {
	records := make([]string, 0, len(c.Roots))
	for _, r := range c.Roots {
		records = append(records, r.Key+"\t"+r.Root)
	}

	return strings.Join(records, "\n")
}

// StandaloneDaemonEnv builds the daemon environment for standalone web mode:
// daemon-scope settings plus the agent execution settings and provider keys
// the daemon forwards to its on-demand Node worker.
func (c *Config) StandaloneDaemonEnv() map[string]string {
	e := c.AgentEnv()
	maps.Copy(e, c.DaemonEnv())

	putIf(e, KeyExecutionIdleMS, c.ExecutionIdleMS)

	if c.DaemonURL == "" {
		delete(e, KeyDaemonURL)
	}

	if c.Model == "" {
		delete(e, KeyModel)
	}

	return e
}

func putIf(m map[string]string, k, v string) {
	if v != "" {
		m[k] = v
	}
}
