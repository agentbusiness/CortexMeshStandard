//! This node's capability card: a projection of what the app and its plugins already report,
//! nothing typed by hand, then what only the app adds ([`crate::Host::amend_card`]). Refreshed on
//! a timer and on change; sent to every connected member.

use crate::config::Config;
use crate::host::Ctx;
use cortex_protocol::contracts::frame::{self, Machine, PluginInfo, Session, SessionStatus};
use cortex_protocol::contracts::graph::{knowledge, methods as graph_methods};
use cortex_protocol::contracts::mesh::{Card, LanguageCard, ModelCard, PluginCard, ProjectCard};
use cortex_protocol::contracts::model::{self, LiveMetrics, ModelInfo, Priority, SlotsResult};
use cortex_protocol::contracts::now_ms;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

/// The frame's family of language plugins (`lang-<language>`, [`cortex_protocol::contracts::FAMILIES`]).
const LANG_FAMILY: &str = "lang";

/// A session that ran within this long counts as a person working here.
const ACTIVE_WINDOW_MS: u64 = 10 * 60 * 1000;

async fn get<T: serde::de::DeserializeOwned>(ctx: &Ctx, method: &str, params: Value) -> Option<T> {
    let value = tokio::time::timeout(Duration::from_secs(5), ctx.call(method, params)).await.ok()?.ok()?;
    serde_json::from_value(value).ok()
}

fn free_memory() -> u64 {
    let Ok(mut system) = sysinfo::System::new() else { return 0 };
    system.refresh_memory();
    system.available_memory()
}

/// The app's plugins as its frame lists them; none when it does not answer.
pub async fn plugins(ctx: &Ctx) -> Vec<PluginInfo> {
    get::<Value>(ctx, frame::methods::PLUGINS_LIST, json!({})).await.and_then(|v| serde_json::from_value(v.get("plugins").cloned().unwrap_or(Value::Null)).ok()).unwrap_or_default()
}

/// A plugin that runs here itself (not a category a client of the frame serves, such as one
/// borrowed from a member).
pub fn own(plugin: &PluginInfo) -> bool {
    plugin.transport != frame::transports::WEBSOCKET
}

/// An own plugin of `category` that serves now.
pub fn serving(plugin: &PluginInfo, category: &str) -> bool {
    plugin.category == category && plugin.state == frame::STATE_ACTIVE && own(plugin)
}

/// SHA-256 over a plugin's live data folders (relative paths and contents), empty when it has none.
fn data_hash(live_root: Option<&Path>, plugin_id: &str) -> String {
    let Some(live) = live_root else { return String::new() };
    let plugin = live.join("plugins").join(plugin_id);
    let mut files: BTreeMap<String, std::path::PathBuf> = BTreeMap::new();
    for dir in [plugin.join("data"), plugin.join("backend").join("data")] {
        if !dir.is_dir() {
            continue;
        }
        let mut stack = vec![dir.clone()];
        while let Some(current) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&current) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if let Ok(relative) = path.strip_prefix(&plugin) {
                    files.insert(relative.to_string_lossy().into_owned(), path);
                }
            }
        }
    }
    if files.is_empty() {
        return String::new();
    }
    let mut hasher = Sha256::new();
    for (relative, path) in files {
        hasher.update(relative.as_bytes());
        hasher.update([0]);
        if let Ok(bytes) = std::fs::read(&path) {
            hasher.update(&bytes);
        }
        hasher.update([0]);
    }
    hex::encode(hasher.finalize())
}

/// The git executable: the usual places first (an app started from the desktop has a short
/// `PATH`), then `PATH`.
fn git_program() -> Option<std::path::PathBuf> {
    #[cfg(unix)]
    const PLACES: &[&str] = &["/opt/homebrew/bin/git", "/usr/local/bin/git", "/usr/bin/git"];
    #[cfg(windows)]
    const PLACES: &[&str] = &[r"C:\Program Files\Git\cmd\git.exe"];
    #[cfg(unix)]
    const NAME: &str = "git";
    #[cfg(windows)]
    const NAME: &str = "git.exe";
    if let Some(found) = PLACES.iter().map(Path::new).find(|candidate| candidate.is_file()) {
        return Some(found.to_path_buf());
    }
    std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).map(|dir| dir.join(NAME)).find(|git| git.is_file()))
}

/// A repository's identity: its root commit (read-only git).
fn repository_id(root: &str) -> Option<String> {
    let git = git_program()?;
    let output = std::process::Command::new(git).env_remove("CORTEX_FRAME_TOKEN").arg("-C").arg(root).args(["rev-list", "--max-parents=0", "HEAD"]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout).lines().next().map(|line| line.trim().to_owned()).filter(|id| !id.is_empty())
}

/// The models this computer serves itself, each with the name a call gives to reach it (its
/// plugin): every active plugin of the `model` category, asked for its `model.info`. A model
/// borrowed from another app on this machine is that app's, and left out.
pub async fn local_models(ctx: &Ctx) -> Vec<(String, ModelInfo)> {
    local_models_of(ctx, &plugins(ctx).await).await
}

async fn local_models_of(ctx: &Ctx, plugins: &[PluginInfo]) -> Vec<(String, ModelInfo)> {
    let mut models = Vec::new();
    for plugin in plugins.iter().filter(|plugin| serving(plugin, model::CATEGORY)) {
        if let Some(info) = get::<ModelInfo>(ctx, model::methods::INFO, for_model(&plugin.plugin_id)).await.filter(|info| !info.borrowed()) {
            models.push((plugin.plugin_id.clone(), info));
        }
    }
    models
}

/// The params of a `model.*` call for one of this computer's models.
pub fn for_model(plugin: &str) -> Value {
    json!({ model::PLUGIN_PARAM: plugin })
}

/// How stale a card's gauges may get at a member: a card is pushed at least this often while
/// they move, even when nothing else on it changed.
const GAUGES_EVERY_MS: u64 = 600_000;

/// The card's gauges: what moves all the time and decides nothing at once (free memory,
/// a model's measured speeds and load time, the GPUs and serving figures an app adds). They travel with every push, but a
/// change of theirs alone pushes the card only once per [`GAUGES_EVERY_MS`].
const GAUGES: [&str; 3] = ["free_memory_bytes", "gpus", "serving"];
const MODEL_GAUGES: [&str; 3] = ["tok_s", "prefill_tok_s", "load_ms"];
/// What says how busy a model is.
const MODEL_LOAD: [&str; 4] = ["slots_busy", "busy_foreground", "queued", "loaded"];

/// What a card says, to tell whether it changed: everything but the moment it was built and its
/// gauges, with the gauges' period in their place so that they reach the members now and then.
/// Without `with_load` the load of its models is left out too.
pub fn fingerprint(card: &Card, with_load: bool) -> String {
    let mut value = serde_json::to_value(card).unwrap_or(Value::Null);
    if let Some(object) = value.as_object_mut() {
        object.remove("updated_ms");
        for gauge in GAUGES {
            object.remove(gauge);
        }
        if let Some(Value::Array(models)) = object.get_mut("models") {
            for model in models.iter_mut().filter_map(Value::as_object_mut) {
                for gauge in MODEL_GAUGES.iter().chain(MODEL_LOAD.iter().filter(|_| !with_load)) {
                    model.remove(*gauge);
                }
            }
        }
        object.insert("gauges_period".to_owned(), json!(card.updated_ms / GAUGES_EVERY_MS));
    }
    hex::encode(Sha256::digest(value.to_string().as_bytes()))
}

/// Slots a person waits for.
fn foreground(slots: &SlotsResult) -> u32 {
    slots.slots.iter().filter(|slot| slot.busy && slot.priority == Some(Priority::Foreground)).count() as u32
}

/// The model's measured speeds and load time, as its slots carry them (0: not measured).
fn speeds(model: &mut ModelCard, metrics: Option<&LiveMetrics>) {
    let Some(metrics) = metrics else { return };
    model.tok_s = metrics.decode_tps_per_stream;
    model.prefill_tok_s = metrics.prefill_tps;
    model.load_ms = metrics.load_ms;
}

/// The model's load now: busy slots, those a person waits for, the queue. A model that answers no
/// `model.slots` (one an app adds itself) keeps what its card says.
pub async fn refresh_load(ctx: &Ctx, model: &mut ModelCard) {
    if let Some(slots) = get::<SlotsResult>(ctx, model::methods::SLOTS, for_model(&model.plugin)).await {
        model.slots_busy = slots.busy;
        model.busy_foreground = foreground(&slots);
        model.queued = slots.queued;
        model.loaded = slots.loaded;
        speeds(model, slots.metrics.as_ref());
    }
}

/// This computer's card as the app reports it, then amended by the app.
pub async fn build(ctx: &Ctx, config: &Config, node: &str, name: &str) -> Card {
    let machine: Machine = get(ctx, frame::methods::MACHINE, json!({})).await.unwrap_or_default();
    let plugins = plugins(ctx).await;
    let live_root = ctx.live_root();
    let plugin_cards: Vec<PluginCard> = plugins
        .iter()
        .filter(|plugin| own(plugin))
        .map(|plugin| PluginCard {
            id: if plugin.plugin.is_empty() { plugin.plugin_id.clone() } else { plugin.plugin.clone() },
            category: plugin.category.clone(),
            // The installed package's version (with its build), not the plugin's bare semver: two
            // nodes tell exactly which build each one runs.
            version: if plugin.build.is_empty() { plugin.version.clone() } else { plugin.build.clone() },
            data_hash: data_hash(live_root, if plugin.plugin.is_empty() { &plugin.plugin_id } else { &plugin.plugin }),
            active: plugin.state == frame::STATE_ACTIVE,
        })
        .collect();
    let mut languages = Vec::new();
    // The language family's plugins describe their language (`lang@1`'s `describe`).
    for plugin in plugins.iter().filter(|plugin| cortex_protocol::contracts::family_of(&plugin.category) == Some(LANG_FAMILY) && plugin.state == frame::STATE_ACTIVE) {
        if let Some(description) = get::<Value>(ctx, &format!("{}.describe", plugin.category), json!({})).await
            && let Some(id) = description.get("id").and_then(Value::as_str)
        {
            let version = description.pointer("/server/version").and_then(Value::as_str).unwrap_or_default().to_owned();
            languages.push(LanguageCard { id: id.to_owned(), version });
        }
    }
    // Every model this computer serves; one borrowed from another app on this machine is that
    // app's: not shown here.
    let mut models = Vec::new();
    for (plugin, info) in local_models_of(ctx, &plugins).await {
        let slots: Option<SlotsResult> = get(ctx, model::methods::SLOTS, for_model(&plugin)).await;
        let mut card = ModelCard {
            plugin,
            model_id: info.model_id,
            variant: info.variant,
            family: info.family,
            tags: info.tags,
            ctx_total: info.ctx_total,
            ctx_needed: info.extra.get("ctx_needed").and_then(serde_json::Value::as_u64).map_or(info.ctx_total, |needed| needed as u32),
            slots: info.slots,
            slots_busy: slots.as_ref().map(|slots| slots.busy).unwrap_or(0),
            busy_foreground: slots.as_ref().map(foreground).unwrap_or(0),
            queued: slots.as_ref().map(|slots| slots.queued).unwrap_or(0),
            loaded: slots.as_ref().is_some_and(|slots| slots.loaded),
            ..ModelCard::default()
        };
        // The slots carry the model's recent throughput; `model.metrics` is optional and most
        // models do not answer it (seen: tens of thousands of refused calls a day).
        speeds(&mut card, slots.as_ref().and_then(|slots| slots.metrics.as_ref()));
        models.push(card);
    }
    let sessions: Vec<Session> =
        get::<Value>(ctx, frame::methods::SESSION_LIST, json!({})).await.and_then(|v| serde_json::from_value(v.get("sessions").cloned().unwrap_or(Value::Null)).ok()).unwrap_or_default();
    let now = now_ms();
    let running = sessions.iter().filter(|session| session.status == SessionStatus::Running).count() as u32;
    let agents_running = sessions.iter().filter(|session| session.status == SessionStatus::Running && session.agent.is_some()).count() as u32;
    let user_active = sessions.iter().any(|session| session.agent.is_none() && now.saturating_sub(session.updated_ms) < ACTIVE_WINDOW_MS);
    let projects: Vec<Value> = get::<Value>(ctx, frame::methods::PROJECT_LIST, json!({})).await.and_then(|v| v.get("projects").and_then(Value::as_array).cloned()).unwrap_or_default();
    let repositories: Vec<String> = projects.iter().filter_map(|project| project.get("root").and_then(Value::as_str)).filter_map(repository_id).collect();
    let mut project_cards = Vec::new();
    for project in &projects {
        let Some(id) = project.get("id").and_then(Value::as_str) else { continue };
        let name = project.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
        let created_ms = project.get("created_ms").and_then(Value::as_u64).unwrap_or(0);
        let flows = project.get("flows").and_then(|flows| serde_json::from_value(flows.clone()).ok()).unwrap_or_default();
        project_cards.push(ProjectCard { id: id.to_owned(), name, description: description(ctx, id).await, created_ms, flows });
    }
    // The flows running here: the active plugins of the chat flow family.
    let mut flows: Vec<String> = plugins.iter().filter(|plugin| plugin.state == "active").filter_map(|plugin| frame::flows::flow_of(&plugin.category).map(str::to_owned)).collect();
    flows.sort();
    flows.dedup();
    let mut card = Card {
        node: node.to_owned(),
        name: name.to_owned(),
        software: config.software.clone(),
        app: config.app.clone(),
        sharing_priority: Some(config.sharing_priority),
        version: config.version.clone(),
        standard: cortex_protocol::STANDARD_VERSION.to_owned(),
        flows,
        chip: machine.chip,
        memory_bytes: machine.memory_bytes,
        cpu_cores: machine.cpu_cores,
        gpu_cores: machine.gpu_cores,
        os_version: machine.os_version,
        free_memory_bytes: free_memory(),
        on_mains: on_mains(),
        user_active,
        models,
        uses: Vec::new(),
        gpus: Vec::new(),
        serving: None,
        plugins: plugin_cards,
        services: Vec::new(),
        languages,
        // What only the app knows (its containers, its agents' limit) it adds in `amend_card`.
        docker: false,
        sessions_running: running,
        agents_running,
        agent_limit: 0,
        repositories,
        projects: project_cards,
        updated_ms: now,
    };
    ctx.amend_card(&mut card).await;
    card
}

/// The project's description from its memory: its opening paragraph (the sidebar shows a line).
async fn description(ctx: &Ctx, project_id: &str) -> String {
    let listed = get::<Value>(ctx, graph_methods::KNOWLEDGE_LIST, json!({"project_id": project_id, "kind": knowledge::DESCRIPTION})).await;
    let text =
        listed.as_ref().and_then(|value| value.get("items")).and_then(Value::as_array).and_then(|items| items.first()).and_then(|item| item.get("text")).and_then(Value::as_str).unwrap_or_default();
    let paragraph = text.trim().split("\n\n").next().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
    match paragraph.char_indices().nth(400) {
        Some((cut, _)) => format!("{}…", paragraph[..cut].trim_end()),
        None => paragraph,
    }
}

/// Whether the machine runs on mains power (macOS `pmset -g batt`; Linux: a mains
/// supply in /sys/class/power_supply that is online); true when it cannot be told (a desktop has
/// no battery).
#[cfg(not(any(target_os = "macos", windows)))]
fn on_mains() -> bool {
    let Ok(supplies) = std::fs::read_dir("/sys/class/power_supply") else { return true };
    let read = |dir: &std::path::Path, file: &str| std::fs::read_to_string(dir.join(file)).unwrap_or_default().trim().to_owned();
    let mains: Vec<_> = supplies.flatten().map(|entry| entry.path()).filter(|dir| read(dir, "type") == "Mains").collect();
    mains.is_empty() || mains.iter().any(|dir| read(dir, "online") == "1")
}

/// Windows: the system's own power status; only a status that says the mains is off is "not on
/// mains".
#[cfg(windows)]
fn on_mains() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS { ACLineStatus: 255, BatteryFlag: 255, BatteryLifePercent: 255, SystemStatusFlag: 0, BatteryLifeTime: u32::MAX, BatteryFullLifeTime: u32::MAX };
    // SAFETY: `status` is a valid, writable SYSTEM_POWER_STATUS for the length of the call.
    let read = unsafe { GetSystemPowerStatus(&mut status) };
    read == 0 || status.ACLineStatus != 0
}

#[cfg(target_os = "macos")]
fn on_mains() -> bool {
    match std::process::Command::new("/usr/bin/pmset").args(["-g", "batt"]).output() {
        Ok(output) => {
            let text = String::from_utf8_lossy(&output.stdout);
            !text.contains("Battery Power")
        }
        Err(_) => true,
    }
}
