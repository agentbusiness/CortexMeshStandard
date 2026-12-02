use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex};

use cortex_call::forward_alpn;
use iroh::endpoint::presets;
use iroh::protocol::Router;
use iroh::{Endpoint, RelayMode};

use crate::Forwarder;
use crate::handler::Handler;
use crate::settings::settings;

/// Binds the forwarder's endpoint on its port, serves every computer that connects, and runs
/// until it is told to stop, on the forwarding protocol of the app `software` ([`forward_alpn`]).
pub(crate) async fn run(software: &str) -> Result<(), String> {
    let settings = settings()?;
    let relay_mode = match settings.relay.clone() {
        Some(relay) => RelayMode::custom([relay]),
        None => RelayMode::Disabled,
    };
    let alpn = forward_alpn(software);
    let endpoint = Endpoint::builder(presets::Minimal)
        .secret_key(settings.secret)
        .alpns(vec![alpn.clone()])
        .relay_mode(relay_mode)
        .bind_addr((Ipv4Addr::UNSPECIFIED, settings.port))
        .map_err(|error| format!("the port {} cannot be used: {error}", settings.port))?
        .bind_addr((Ipv6Addr::UNSPECIFIED, settings.port))
        .map_err(|error| format!("the port {} cannot be used: {error}", settings.port))?
        .bind()
        .await
        .map_err(|error| format!("the forwarder's endpoint cannot be bound: {error}"))?;
    let forwarder = Arc::new(Forwarder { allow: settings.allow, rooms: Mutex::new(HashMap::new()) });
    tracing::info!(id = %endpoint.id(), port = settings.port, relay = ?settings.relay.map(|relay| relay.to_string()), software, limited = forwarder.allow.is_some(), "the call forwarder is running");
    let handler = Handler(forwarder);
    let router = Router::builder(endpoint).accept(alpn, handler).spawn();
    let mut stop = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).map_err(|error| error.to_string())?;
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = stop.recv() => {}
    }
    let _ = router.shutdown().await;
    Ok(())
}
