//! Database-query consent instructions conditioned on connected MCP database servers.

use codeberg_mcp::McpServerStatus;

use crate::prompts::dynamic::McpPromptServer;

/// Built-in multi-db MCP server name (`agent/src/core/mcp/builtin.ts`).
pub const DBMCP_SERVER_NAME: &str = "codeberg-db";

const DATABASE_WORDS: &[&str] = &[
    "bigquery",
    "cassandra",
    "clickhouse",
    "database",
    "databases",
    "db",
    "dynamodb",
    "mariadb",
    "mongo",
    "mongodb",
    "mysql",
    "pg",
    "postgres",
    "postgresql",
    "redis",
    "snowflake",
    "sql",
    "sqlite",
];

/// Scenarios pinned into the system prompt whenever a live database MCP server is connected.
pub const DATABASE_QUERY_EXAMPLES: &str = r#"<example>
<question>What query loads a user's orders?</question>
<do>
Search the index. Grep the table, collection, or repository name, then read the statement and its call site. Answer from that code and cite it. The user asked what the code does, so leave the live database alone.
</do>
</example>
<example>
<question>How many orders are open right now?</question>
<do>
Find the code's orders query and cite the statement and call site. Then execute that same statement, or the count it implies, with the database tools the connected server advertised. If the index has no such query, say so. Do not compose a new statement and run it.
</do>
</example>
<example>
<question>On the app database, run: SELECT status, count(*) FROM orders GROUP BY status</question>
<do>
The user defined the path: the statement and the database. Execute that statement. Also search the index for the same statement or table, and cite the owning code when it is there.
</do>
</example>
<example>
<question>Does the orders table the API writes match what is actually stored?</question>
<do>
From the index, collect the statement, the table or collection, and the columns or fields the code writes. Then inspect that same object with the database tools the server advertised. Compare the code citation with the live shape. Start from the code's object, not from a catalog listing you then try to attach to a file.
</do>
</example>
<example>
<question>Write a query for orders placed yesterday that are still unpaid.</question>
<do>
Study the indexed code first: how orders are stored, which columns or fields the code filters on, and which database indexes migrations or existing queries already use. Draft a read that follows those indexes. Show the query and what it does, then wait:

This reads unpaid orders created yesterday. It filters on status and created_at, which the orders index already covers, and it does not change data.

SELECT id, status, created_at
FROM orders
WHERE status = 'unpaid'
  AND created_at >= CURRENT_DATE - INTERVAL '1 day'
  AND created_at < CURRENT_DATE

Ask "Should I run this?" Execute it only after the user says yes. If the code queries a document collection instead of SQL, show the filter that code's driver would run, with the same plain description and the same question before running it.
</do>
</example>
<example>
<question>Show me the schema.</question>
<do>
Search the index for the schema this repository defines: migrations, models, and the queries that name tables or collections. The user named no connection, database, or statement. Report that code. Ask which live object to inspect, or follow a connection and object their message already named.
</do>
</example>"#;

/// Code-first live database query rules matching `agent/src/core/prompts/database.ts`.
pub const DATABASE_INSTRUCTIONS: &str = concat!(
    "\n",
    "Database queries:\n",
    "Respect the index. Always look for the query in the indexed code before you execute it against a database. Find the statement and its call site with the code-search tools. Execute against the database only after that, unless the user has explicitly defined the path to take.\n\n",
    "A path from the code is a statement, table, collection, or key you found in the index, together with the call site that runs it. A path from the user is an explicit connection, statement, object, or sequence of steps in their message. Follow a user path, and still cite matching code when the index has it. A repository name or a similar word in an unrelated file is not a path. A statement you composed is not a path until the user agrees to run it.\n\n",
    "When the user asks you to come up with a query, learn that database from the indexed code: the statements, the tables or collections, the filters, and the database indexes migrations or queries already use. Write the query in the language that code uses, and use those database indexes where they fit. Show the user the query. Say in plain language what it would read or change. Ask whether to run it, and execute it only after they say yes.\n\n",
    "A connected database server's tool names, arguments, and descriptions are the ones that server advertised. Use those tools for the live step. Do not assume a fixed catalog.\n\n"
);

/// Full database instructions block including worked query examples.
pub fn database_instructions() -> String {
    format!("{DATABASE_INSTRUCTIONS}{DATABASE_QUERY_EXAMPLES}")
}

/// Returns `true` when any connected MCP server exposes live database access.
pub fn offers_database(servers: &[McpPromptServer]) -> bool {
    servers
        .iter()
        .any(|server| matches!(server.status, McpServerStatus::Connected { .. }) && is_db(server))
}

fn is_db(server: &McpPromptServer) -> bool {
    if server.name == DBMCP_SERVER_NAME {
        return true;
    }

    let name_match = has_database_word(&server.name);

    if name_match {
        return true;
    }

    server
        .tools
        .iter()
        .any(|tool| has_database_word(&tool.name))
}

fn has_database_word(name: &str) -> bool {
    name.to_ascii_lowercase()
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .any(|token| DATABASE_WORDS.contains(&token))
}
