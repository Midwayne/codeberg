Add servers for issue trackers, databases, and other services. Built-in source tools work without them.

## Add a server

1. Open **Settings → MCP servers**.
2. Choose the current project or **All projects**.
3. Enter a unique name and the server's configuration.
4. Choose **Add MCP server**. It is available on the next chat turn.

::: tabs
== HTTP server
```json
{
  "url": "https://your-service.example/mcp",
  "headers": {
    "Authorization": "Bearer ${env:MCP_TOKEN}"
  }
}
```
== Local process
Install the executable first:

```json
{
  "command": "your-mcp-server",
  "args": []
}
```

Processes get 15 seconds to start, so `uvx` and `npx` launchers work.
:::

Saving does not prove the server is reachable; check Settings warnings. MCP tools can change outside data, so say what actions you allow.

## Configure a file

`~/.codeberg/mcp.json` holds shared servers under `mcpServers`:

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

| Placeholder | Becomes |
| --- | --- |
| `${env:NAME}`, `${NAME}` | Environment value |
| `${workspaceFolder}` | Selected project directory |
| `${userHome}` | Your home directory |

Export secrets before launching; secret names saved in Codeberg config are not forwarded. Reuse another file with `codeberg config set CODEBERG_MCP_CONFIG=~/.cursor/mcp.json`.

::: details Discovery order
Lowest priority first; later definitions replace the same name:

1. Global `mcp.json`
2. `.cursor/mcp.json`, then `.codeberg/mcp.json`, in the project directory and each repository
3. Files in `CODEBERG_MCP_CONFIG`
4. The project's stored configuration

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
