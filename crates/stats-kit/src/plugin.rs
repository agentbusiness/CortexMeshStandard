//! An app's `stats` plugin (`stats@1`), whole. Every process of the app hands its rows here
//! (`stats.record`) once per window; they are written as day files under `<home>/stats` and
//! queued, and delivered ([`crate::deliver::run`]) through the frame's mesh. An app's plugin is
//! one line: `cortex_stats_kit::plugin::main(name, version, repo)`.

use crate::deliver::{Collectors, Outbox};
use cortex_protocol::contracts::lifecycle::{Hello, ProbeCheck, ProbeReport};
use cortex_protocol::contracts::mesh::{Card, OfferedService, ServiceCallParams, ServicesResult, methods as mesh};
use cortex_protocol::contracts::reports::{self, RecordParams, SendParams, SendResult};
use cortex_protocol::{BoxFuture, Call, Ctx, Plugin, RpcError, codes, parse_params, run_plugin};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

struct Stats {
    /// One writer at a time: two batches of one process must not rewrite a day file together.
    writing: Arc<Mutex<()>>,
    delivering: Arc<AtomicBool>,
    repo: String,
}

/// The mesh as the frame offers it to a plugin.
struct ThroughFrame(Ctx);

impl Collectors for ThroughFrame {
    fn services(&self) -> BoxFuture<'_, Option<Vec<OfferedService>>> {
        Box::pin(async move {
            let answer = self.0.call(mesh::SERVICES, json!({})).await.ok()?;
            serde_json::from_value::<ServicesResult>(answer).ok().map(|result| result.services)
        })
    }

    fn me(&self) -> BoxFuture<'_, Option<(Card, String)>> {
        Box::pin(async move {
            let card: Card = serde_json::from_value(self.0.call(mesh::CARD, json!({})).await.ok()?).ok()?;
            let version = self.0.frame_version().unwrap_or_else(|| card.version.clone());
            Some((card, version))
        })
    }

    fn send(&self, node: String, params: SendParams) -> BoxFuture<'static, Result<SendResult, String>> {
        let ctx = self.0.clone();
        Box::pin(async move {
            let params = serde_json::to_value(params).map_err(|e| e.to_string())?;
            let call = ServiceCallParams { method: reports::methods::SEND.to_owned(), params, node };
            let answer = ctx.call(mesh::SERVICE_CALL, serde_json::to_value(call).map_err(|e| e.to_string())?).await.map_err(|e| e.message)?;
            serde_json::from_value(answer).map_err(|e| e.to_string())
        })
    }
}

impl Stats {
    async fn record(&self, ctx: &Ctx, params: Value) -> Result<Value, RpcError> {
        let batch: RecordParams = parse_params(params)?;
        let root = ctx.stats_root();
        let writing = self.writing.clone();
        let written = tokio::task::spawn_blocking(move || {
            let _writing = writing.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            crate::files::store(&root, batch)
        })
        .await
        .map_err(|error| RpcError::internal(error.to_string()))?
        .map_err(|error| RpcError::new(codes::INVALID_PARAMS, error))?;
        Ok(json!({"written": written}))
    }

    /// Start delivering, once.
    fn deliver(&self, ctx: Ctx) {
        if self.delivering.swap(true, Ordering::SeqCst) {
            return;
        }
        tokio::spawn(crate::deliver::run(ctx.stats_root(), self.repo.clone(), Outbox::default(), ThroughFrame(ctx)));
    }
}

impl Plugin for Stats {
    fn handle(&self, ctx: Ctx, call: Call) -> BoxFuture<'static, Result<Value, RpcError>> {
        self.deliver(ctx.clone());
        let this = Stats { writing: self.writing.clone(), delivering: self.delivering.clone(), repo: self.repo.clone() };
        Box::pin(async move {
            match call.method.as_str() {
                reports::methods::RECORD => this.record(&ctx, call.params).await,
                other => Err(RpcError::not_found(format!("stats does not serve `{other}`"))),
            }
        })
    }

    fn probe(&self, ctx: Ctx) -> BoxFuture<'static, Result<ProbeReport, RpcError>> {
        Box::pin(async move {
            let root = ctx.stats_root();
            let made = std::fs::create_dir_all(&root);
            let check = ProbeCheck { name: "the stats folder can be written".into(), ok: made.is_ok(), detail: made.err().map(|e| format!("{}: {e}", root.display())).unwrap_or_default(), ms: 0 };
            Ok(ProbeReport { ok: check.ok, checks: vec![check] })
        })
    }

    fn activate(&self, ctx: Ctx) -> BoxFuture<'static, Result<(), RpcError>> {
        self.deliver(ctx);
        Box::pin(async { Ok(()) })
    }
}

/// The plugin's whole `main`: `name` and `version` are the plugin's own, `repo` the repository
/// its app is released from (a collector manages an app by it).
pub fn main(name: &str, version: &str, repo: &str) {
    crate::start("CORTEX_LOG", "info", name, version);
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("{name}: cannot start the async runtime: {error}");
            std::process::exit(1);
        }
    };
    let code = runtime.block_on(async {
        let mut hello = Hello::new(name, version, reports::STATS, "stats@1");
        hello.provides = vec![reports::methods::RECORD.to_owned()];
        let plugin = Arc::new(Stats { writing: Arc::new(Mutex::new(())), delivering: Arc::new(AtomicBool::new(false)), repo: repo.to_owned() });
        match run_plugin(hello, plugin).await {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("{name}: {error}");
                1
            }
        }
    });
    std::process::exit(code);
}
