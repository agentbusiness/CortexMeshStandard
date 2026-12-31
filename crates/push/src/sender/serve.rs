//! The sender's HTTP: its key and the wake address, served plainly for the proxy in front of it.

use std::convert::Infallible;
use std::io::ErrorKind;
use std::net::{Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::header::{CACHE_CONTROL, CONTENT_TYPE, HeaderValue, RETRY_AFTER};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::TcpListener;

use crate::apns::Apns;
use crate::fcm::Fcm;
use crate::limit::{Limit, WINDOW};
use crate::settings::Settings;

/// Where phones fetch the key they seal their tokens to.
pub(crate) const KEY_PATH: &str = "/push/v1/key";
/// Where computers ask for a wake.
const WAKE_PATH: &str = "/push/v1/wake";
/// The longest wake taken (a sealed token is far shorter).
const BODY_MOST: usize = 16 * 1024;
/// How long a caller may take to send its request.
const READ_TIME: Duration = Duration::from_secs(10);
/// How long Apple or Google may take to answer one request: less than a caller waits for the wake.
const PLATFORM_TIME: Duration = Duration::from_secs(8);

/// What every request is answered with.
pub(crate) struct Sender {
    /// The seal key's private half.
    pub seal: [u8; 32],
    /// Apple's push service, when its key is given.
    pub apns: Option<Apns>,
    /// Google's, when its service account is given.
    pub fcm: Option<Fcm>,
    /// The wakes each token had this minute.
    pub limit: Limit,
    /// The connections to Apple and Google, kept open between wakes.
    pub client: reqwest::Client,
    /// The answer at [`KEY_PATH`].
    key: Bytes,
}

/// Serves on the settings' port until listening fails.
pub(crate) async fn serve(settings: Settings) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .timeout(PLATFORM_TIME)
        .user_agent(concat!("cortex-push-sender/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| format!("it has no web client: {error}"))?;
    let public = STANDARD.encode(cortex_push::public_key(&settings.seal));
    let key = Bytes::from(serde_json::json!({"key": public}).to_string());
    let sender = Arc::new(Sender { seal: settings.seal, apns: settings.apns, fcm: settings.fcm, limit: Limit::default(), client, key });
    let listener = TcpListener::bind(SocketAddr::from((Ipv6Addr::UNSPECIFIED, settings.port))).await.map_err(|error| format!("port {} cannot be listened on: {error}", settings.port))?;
    tracing::info!(port = settings.port, key = %public, apple = sender.apns.is_some(), google = sender.fcm.is_some(), "the push sender serves");
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new()).header_read_timeout(READ_TIME);
    loop {
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            // A caller that left before it was taken: the next one is.
            Err(error) if matches!(error.kind(), ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset) => continue,
            Err(error) => return Err(format!("it takes no more connections: {error}")),
        };
        let sender = Arc::clone(&sender);
        let service = service_fn(move |request: Request<Incoming>| {
            let sender = Arc::clone(&sender);
            async move { Ok::<_, Infallible>(answer(&sender, request).await) }
        });
        let connection = http.serve_connection(TokioIo::new(stream), service);
        tokio::spawn(async move {
            if let Err(error) = connection.await {
                tracing::debug!(%error, "a connection ended before its answer");
            }
        });
    }
}

/// The answer to one request.
async fn answer(sender: &Sender, request: Request<Incoming>) -> Response<Full<Bytes>> {
    let path = request.uri().path();
    if path == KEY_PATH {
        if request.method() != Method::GET {
            return text(StatusCode::METHOD_NOT_ALLOWED, "the key is read with GET");
        }
        let mut response = Response::new(Full::new(sender.key.clone()));
        response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        // A key that changed is fetched anew at once.
        response.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        return response;
    }
    if path != WAKE_PATH {
        return text(StatusCode::NOT_FOUND, "the push sender serves GET /push/v1/key and POST /push/v1/wake");
    }
    if request.method() != Method::POST {
        return text(StatusCode::METHOD_NOT_ALLOWED, "a wake is sent with POST");
    }
    let body = match tokio::time::timeout(READ_TIME, Limited::new(request.into_body(), BODY_MOST).collect()).await {
        Ok(Ok(collected)) => collected.to_bytes(),
        Ok(Err(_)) => return text(StatusCode::BAD_REQUEST, "the wake could not be read, or is longer than a wake"),
        Err(_) => return text(StatusCode::REQUEST_TIMEOUT, "the wake did not arrive in time"),
    };
    let (status, why) = crate::wake::wake(sender, &body).await;
    text(status, &why)
}

/// An answer of `status` that says `why` in plain words.
fn text(status: StatusCode, why: &str) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(why.to_owned())));
    *response.status_mut() = status;
    if !why.is_empty() {
        response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    }
    if status == StatusCode::TOO_MANY_REQUESTS {
        response.headers_mut().insert(RETRY_AFTER, HeaderValue::from(WINDOW.as_secs()));
    }
    response
}
