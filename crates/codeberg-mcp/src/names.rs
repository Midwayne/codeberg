//! Collision-safe, provider-compatible MCP tool namespacing matching `agent/src/core/mcp/names.ts`.

use std::collections::{BTreeMap, BTreeSet};

use crate::types::{McpToolDescriptor, NamespacedMcpTool};

/// Maximum tool identifier length enforced by model providers such as Anthropic.
pub const MAX_TOOL_NAME: usize = 64;

const FNV_OFFSET_BASIS: u32 = 2_166_136_261;
const FNV_PRIME: u32 = 16_777_619;

/// Returns true when a tool name uses the deferred MCP prefix (`mcp_`).
pub fn is_deferred_mcp_tool(name: &str) -> bool {
    name.starts_with("mcp_")
}

/// Produces a stable provider-safe tool name (`mcp_<server>_<tool>`) up to 64 ASCII characters.
///
/// Mirrors `mcpToolName` in `agent/src/core/mcp/names.ts` exactly for non-colliding pairs.
pub fn mcp_tool_name(server: &str, tool: &str) -> String {
    let s = sanitize_or_default(server, "server");
    let t = sanitize_or_default(tool, "tool");
    let candidate = format!("mcp_{s}_{t}");

    if candidate.len() <= MAX_TOOL_NAME {
        return candidate;
    }

    let prefix = format!("mcp_{s}_");
    let budget = MAX_TOOL_NAME.saturating_sub(prefix.len());

    if budget < 8 {
        let hashed = format!("mcp_{}", short_hash(&format!("{server}:{tool}")));

        return truncate_ascii(&hashed, MAX_TOOL_NAME);
    }

    format!("{prefix}{}", truncate_ascii(&t, budget))
}

/// Assigns deterministic, collision-free namespaced identifiers across a batch of tools.
///
/// Non-colliding tools keep the exact `mcp_tool_name(server, tool)` identifier. When two
/// distinct `(server, tool)` pairs map to the same identifier (for example `a-b`/`c` vs
/// `a_b`/`c`, or truncated names past 64 chars), colliding entries receive a short FNV-1a
/// hash suffix so every distinct tool remains uniquely callable.
pub fn assign_namespaced_tools(tools: Vec<McpToolDescriptor>) -> Vec<NamespacedMcpTool> {
    let mut sorted = tools;
    sorted.sort_by(|a, b| a.server.cmp(&b.server).then_with(|| a.name.cmp(&b.name)));

    let mut counts: BTreeMap<String, usize> = BTreeMap::new();

    for tool in &sorted {
        *counts
            .entry(mcp_tool_name(&tool.server, &tool.name))
            .or_insert(0) += 1;
    }

    let mut used: BTreeSet<String> = BTreeSet::new();
    let mut assigned = Vec::with_capacity(sorted.len());

    for descriptor in sorted {
        let base = mcp_tool_name(&descriptor.server, &descriptor.name);
        let is_colliding = counts.get(&base).copied().unwrap_or(0) > 1;

        let namespaced_name = if !is_colliding && used.insert(base.clone()) {
            base
        } else {
            disambiguate_name(&base, &descriptor.server, &descriptor.name, &mut used)
        };

        assigned.push(NamespacedMcpTool {
            namespaced_name,
            descriptor,
        });
    }

    assigned
}

fn disambiguate_name(base: &str, server: &str, tool: &str, used: &mut BTreeSet<String>) -> String {
    let seed = format!("{server}:{tool}");
    let hash = short_hash(&seed);

    for attempt in 0..usize::MAX {
        let suffix = if attempt == 0 {
            format!("_{hash}")
        } else {
            format!("_{hash}_{attempt}")
        };

        let prefix_budget = MAX_TOOL_NAME.saturating_sub(suffix.len());
        let trimmed = truncate_ascii(base, prefix_budget)
            .trim_end_matches('_')
            .to_string();
        let candidate = format!("{trimmed}{suffix}");

        if used.insert(candidate.clone()) {
            return candidate;
        }
    }

    unreachable!("collision disambiguation always terminates within usize")
}

fn sanitize_or_default(input: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_underscore = true;

    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_underscore = false;
        } else if !prev_underscore {
            out.push('_');
            prev_underscore = true;
        }
    }

    if out.ends_with('_') {
        out.pop();
    }

    if out.is_empty() {
        fallback.to_string()
    } else {
        out
    }
}

fn short_hash(input: &str) -> String {
    let mut hash = FNV_OFFSET_BASIS;

    // Match JS charCodeAt() UTF-16 code units for byte-for-byte parity with names.ts.
    for unit in input.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(FNV_PRIME);
    }

    to_base36(hash)
}

fn to_base36(mut value: u32) -> String {
    if value == 0 {
        return "0".to_string();
    }

    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut buf = Vec::with_capacity(7);

    while value > 0 {
        let idx = (value % 36) as usize;
        buf.push(DIGITS[idx]);
        value /= 36;
    }

    buf.reverse();

    String::from_utf8(buf).expect("base36 digits are valid ASCII")
}

fn truncate_ascii(input: &str, max_len: usize) -> String {
    input.chars().take(max_len).collect()
}
