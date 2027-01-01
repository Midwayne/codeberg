Add servers for issue trackers, databases, and other services. Built-in source tools work without them.

## Add a server

Codeberg reads servers from `mcp.json` files, in the same format as Cursor.

1. Choose the file:
   - `~/.codeberg/mcp.json` for all projects.
   - `mcp.json` in the project's config directory, listed under **Settings → Projects → Config files**, for one project.
2. Add the server under `mcpServers` with a unique name.
3. Export any secrets it references before launching Codeberg.
4. Open **Settings → MCP servers** and check that it is listed. It is available on the next chat turn.

Settings shows the scope of the last valid definition. If a project entry is invalid, a global server with the same name can still run. Check the warning and turn off the server for this project if needed.

::: tabs
== Streamable HTTP
```json
{
  "url": "https://your-service.example/mcp",
  "headers": {
    "Authorization": "Bearer ${env:MCP_TOKEN}"
  }
}
```
== Local process (stdio)
Install the executable first:

```json
{
  "command": "your-mcp-server",
  "args": []
}
```

Processes get 15 seconds to start, so `uvx` and `npx` launchers work.
:::

Codeberg supports **stdio** (`command`) and **Streamable HTTP** (`url`, typically ending in `/mcp`). The legacy 2024-11-05 **HTTP+SSE** transport (for example `type: "sse"` or `/sse` endpoints) is retired and returns `unsupported_mcp_transport`. Migrate remote servers to a Streamable HTTP endpoint (typically `/mcp`) and update `url` (and remove `type: "sse"` if set).

Each example is one server's entry. A full file looks like this:

```json
{
  "mcpServers": {
    "my-service": {
      "command": "your-mcp-server",
      "args": [],
      "env": { "MCP_TOKEN": "${env:MCP_TOKEN}" }
    }
  }
}
```

A listed server is not proven reachable; check the warnings in **Settings → MCP servers**. MCP tools can change outside data, so say what actions you allow.

| Placeholder | Becomes |
| --- | --- |
| `${env:NAME}`, `${NAME}` | Environment value |
| `${workspaceFolder}` | Selected project directory |
| `${userHome}` | Your home directory |

Secret names saved in Codeberg config are not forwarded. Reuse another file with `codeberg config set CODEBERG_MCP_CONFIG=~/.cursor/mcp.json`.

## Turn a server off

Use the switch beside a server in **Settings → MCP servers** to hide its tools from the selected project. Its configuration stays in its file, so turning it back on needs no setup. The change applies on the next chat turn and does not affect other projects.

To remove a server everywhere, delete its entry from the `mcp.json` file that defines it. If **Settings → MCP servers** says MCP servers are turned off, remove `CODEBERG_MCP_USE=false` from your Codeberg config.

::: details Discovery order
Lowest priority first; later definitions replace the same name:

1. Global `mcp.json`
2. `.cursor/mcp.json`, then `.codeberg/mcp.json`, in the project directory and each repository
3. Files in `CODEBERG_MCP_CONFIG`
4. The project's `mcp.json` in its config directory

`servers` is accepted too; `mcpServers` wins within a file.
:::

## Tool loading

The agent sees each server's catalog and loads what it needs with `load_mcp_tools`. Tools are named `mcp_<server>_<tool>` and never replace built-ins. With the [script playground](/docs/tools#optional-script-playground) on, scripts can call loaded read-only tools.

For handshake or key failures, check Settings warnings and project logs. `CODEBERG_MCP_USE=false` turns off file-configured servers.

## Database MCP

The built-in server supports MongoDB, PostgreSQL, and Redis.

1. Get the binary (source installs: `make build-dbmcp`).
2. Create `spec.yml` in the project's config directory shown in Settings:

   ```yaml
   connections:
     - name: app
       type: postgres
       uri: ${POSTGRES_URI}
       access: read_only
   ```

3. Export the credential, set `CODEBERG_DBMCP_USE=true`, and restart.

Before querying, the agent finds the matching statement and its call site in your code. It shows any new query it writes, explains what it reads or changes, and runs it only after you agree.

::: details Overrides and custom database servers
- `CODEBERG_DBMCP_BIN` overrides the binary; older workspaces may keep `CODEBERG_DBMCP_SPEC` paths.
- The database server ignores `CODEBERG_MCP_USE`. A server you configure named `databases` replaces the built-in one.
- The query rules also apply to any server whose name or tools mention `postgres`, `mysql`, `sql`, `mongo`, or `redis`, so name custom database servers that way.
- A statement or connection you give explicitly is used as written.
- Custom `instructions` in `models.yml` replace these rules.
:::

## Long-running calls

The agent can [start a call in the background and sleep](/docs/tools#let-a-long-tool-work-while-the-agent-sleeps), checking back later. If a server returns its own job handle, the agent saves it, sleeps, and calls that server's status tool; use the server's cancel tool to stop the job.

Restarting Codeberg or editing MCP settings can restart a server and lose its in-memory jobs. Unfinished background calls are marked interrupted, never replayed.
