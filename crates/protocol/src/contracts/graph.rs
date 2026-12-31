//! The memory plugin's methods the mesh keeps its records through (part of `memory@1`): graph
//! nodes and edges, streams, and the project knowledge a card shows. They belong to the mesh's
//! interface: the mesh calls them, the memory plugin (or a frame-free app's own store) serves
//! them, and an app's memory contract re-exports them. Settings are [`super::records::methods`].

pub mod methods {
    /// Nodes and edges written at a moment (`{nodes, edges, layer, at_ms}`). A node or edge put
    /// again takes the properties the put names and keeps every other one it has.
    pub const GRAPH_PUT: &str = "memory.graph.put";
    /// Nodes retired with a reason (`{refs, reason, at_ms?}`); nothing is deleted.
    pub const GRAPH_RETIRE: &str = "memory.graph.retire";
    /// A read-only graph query (`{cypher, params, limit}`) -> `{rows}`.
    pub const GRAPH_QUERY: &str = "memory.graph.query";
    /// This computer's node in the graph: `{}` -> `{key}`.
    pub const GRAPH_MACHINE: &str = "memory.graph.machine";
    /// Records appended to a topic, kept `retention_days`.
    pub const STREAM_APPEND: &str = "memory.stream.append";
    /// A page of a topic's records (`{topic, limit, from_offset?, since_ms?}`) ->
    /// `{records, end, next_offset}`.
    pub const STREAM_READ: &str = "memory.stream.read";
    /// A project's knowledge of one kind (`{project_id, kind}`) -> `{items: [{text}]}`.
    pub const KNOWLEDGE_LIST: &str = "memory.knowledge.list";
}

pub mod topics {
    /// A project's knowledge changed. Data: `{project_id, kind}`.
    pub const KNOWLEDGE_CHANGED: &str = "memory.knowledge.changed";
}

pub mod knowledge {
    /// What the software is, in a short paragraph: one per project, shown first on its card.
    pub const DESCRIPTION: &str = "description";
}
