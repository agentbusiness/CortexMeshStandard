//! The contracts every app on the mesh speaks: the frame's interface (`frame`, `lifecycle`,
//! `records`) and the mesh's (`mesh`, `model`, `service`, `chat`, `frontier`, `graph`,
//! `reports`, `sandbox`).
//!
//! A contract is `<category>@<major>`. Contracts evolve additively within a major version: new
//! optional fields (with `#[serde(default)]`) and new methods only. Renaming or removing anything
//! requires a new major. An app's own contracts live in the app and re-export these.

pub mod frame;
pub mod lifecycle;
pub mod records;

#[cfg(feature = "chat")]
pub mod chat;
#[cfg(feature = "frontier")]
pub mod frontier;
#[cfg(feature = "graph")]
pub mod graph;
#[cfg(feature = "mesh")]
pub mod mesh;
#[cfg(feature = "model")]
pub mod model;
#[cfg(feature = "reports")]
pub mod reports;
#[cfg(feature = "sandbox")]
pub mod sandbox;
#[cfg(feature = "service")]
pub mod service;

/// The plugin families of the frame: a family's plugins are the categories `<family>-<name>`, all
/// speaking the family's contract.
pub const FAMILIES: &[(&str, &str)] = &[("lang", "lang@1"), ("skills", "skills@1"), ("chatflow", "chatflow@1")];

/// The family a category belongs to (`chatflow-<flow>` -> `chatflow`).
pub fn family_of(category: &str) -> Option<&'static str> {
    FAMILIES.iter().map(|(family, _)| *family).find(|family| category.strip_prefix(family).is_some_and(|rest| rest.starts_with('-')))
}

/// The contract of a family category with a valid name (`[a-z0-9-]`, not empty).
pub fn family_contract_of(category: &str) -> Option<&'static str> {
    FAMILIES.iter().find_map(|(family, contract)| {
        let name = category.strip_prefix(family)?.strip_prefix('-')?;
        let valid = !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        valid.then_some(*contract)
    })
}

/// The category of a method: `<category>.<verb>` -> `<category>`.
pub fn category_of(method: &str) -> &str {
    method.split('.').next().unwrap_or(method)
}

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|elapsed| elapsed.as_millis() as u64).unwrap_or(0)
}
