//! Subagent role definitions, extensible role catalog, and scoped tool derivation.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::tools::core::ToolRegistry;

use super::names::{
    ACTING_PREFIXES, ACTING_TOOLS, CONTEXT_CONTROL_TOOLS, MAIN_ONLY_TOOLS, SUBAGENT_TOOL_NAMES,
};

/// Built-in or custom subagent role identifier.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SubagentRole {
    #[default]
    Explorer,
    Worker,
    Custom(String),
}

impl SubagentRole {
    /// Returns the wire string identifier (`explorer`, `worker`, or custom name).
    pub fn as_str(&self) -> &str {
        match self {
            Self::Explorer => "explorer",
            Self::Worker => "worker",
            Self::Custom(name) => name.as_str(),
        }
    }

    /// Parses a role name into a built-in variant or a `Custom` role.
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "explorer" => Self::Explorer,
            "worker" => Self::Worker,
            other => Self::Custom(other.to_owned()),
        }
    }
}

impl fmt::Display for SubagentRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for SubagentRole {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SubagentRole {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::parse(&raw))
    }
}

/// Policy descriptor defining a role's system prompt and tool permissions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleSpec {
    pub role: SubagentRole,
    pub system_preamble: String,
    pub read_only: bool,
    pub allowed_tools: Option<Vec<String>>,
    pub denied_tools: Vec<String>,
}

/// Registry of built-in (`explorer`, `worker`) and custom subagent roles.
#[derive(Debug, Clone)]
pub struct RoleCatalog {
    specs: BTreeMap<String, RoleSpec>,
}

impl Default for RoleCatalog {
    fn default() -> Self {
        let mut catalog = Self {
            specs: BTreeMap::new(),
        };

        catalog.register(RoleSpec {
            role: SubagentRole::Explorer,
            system_preamble: "You are a Codeberg explorer subagent. Investigate and report; \
                never use a tool to change anything, MCP tools included."
                .to_owned(),
            read_only: true,
            allowed_tools: None,
            denied_tools: Vec::new(),
        });

        catalog.register(RoleSpec {
            role: SubagentRole::Worker,
            system_preamble: "You are a Codeberg worker subagent. Change files, services, or \
                data only when the brief explicitly asks you to."
                .to_owned(),
            read_only: false,
            allowed_tools: None,
            denied_tools: Vec::new(),
        });

        catalog
    }
}

impl RoleCatalog {
    /// Creates a catalog populated with built-in `explorer` and `worker` roles.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers or replaces a role specification keyed by its wire name.
    pub fn register(&mut self, spec: RoleSpec) {
        self.specs.insert(spec.role.as_str().to_owned(), spec);
    }

    /// Looks up the policy specification for `role`.
    pub fn get(&self, role: &SubagentRole) -> Option<&RoleSpec> {
        self.specs.get(role.as_str())
    }

    /// Returns all registered role names in deterministic order.
    pub fn names(&self) -> Vec<String> {
        self.specs.keys().cloned().collect()
    }
}

/// Derives the scoped `ToolRegistry` exposed to a subagent at `next_depth`.
///
/// Always strips main-agent-only controls, strips subagent delegation tools when
/// `next_depth >= max_depth`, and enforces `read_only_subset()` plus acting-tool
/// filtering for read-only roles (and unknown roles, failing closed).
pub fn derive_role_tools(
    role: &SubagentRole,
    catalog: &RoleCatalog,
    base: &ToolRegistry,
    next_depth: usize,
    max_depth: usize,
) -> ToolRegistry {
    let spec = catalog.get(role);
    let read_only = spec.is_none_or(|s| s.read_only);
    let candidate = if read_only {
        base.read_only_subset()
    } else {
        base.clone()
    };

    let allow_nesting = next_depth < max_depth && !read_only;
    let allowed: Vec<String> = candidate
        .names()
        .into_iter()
        .filter(|name| is_tool_permitted(name, read_only, allow_nesting, spec))
        .collect();

    let refs: Vec<&str> = allowed.iter().map(String::as_str).collect();
    let mut scoped = candidate.subset(&refs);

    super::tool_wrappers::wrap_subagent_tools(&mut scoped);

    scoped
}

fn is_tool_permitted(
    name: &str,
    read_only: bool,
    allow_nesting: bool,
    spec: Option<&RoleSpec>,
) -> bool {
    if MAIN_ONLY_TOOLS.contains(&name) || CONTEXT_CONTROL_TOOLS.contains(&name) {
        return false;
    }

    if !allow_nesting && SUBAGENT_TOOL_NAMES.contains(&name) {
        return false;
    }

    if read_only && !is_read_only_name(name) {
        return false;
    }

    let Some(spec) = spec else {
        return false;
    };

    if spec.denied_tools.iter().any(|d| d == name) {
        return false;
    }

    match &spec.allowed_tools {
        Some(list) => list.iter().any(|a| a == name),
        None => true,
    }
}

fn is_read_only_name(name: &str) -> bool {
    if ACTING_TOOLS.contains(&name) {
        return false;
    }

    !ACTING_PREFIXES
        .iter()
        .any(|(prefix, reader)| name.starts_with(prefix) && name != *reader)
}
