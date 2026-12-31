//! Files sent to a member as a stream (`mesh.file.send`, served as `mesh.file.put`): what a lent
//! call needs on the lender (the files its declared file params name, [`crate::Lent`]), or a file
//! for the person there (`to_person`). The stream starts with one `Req {name, bytes, sha256,
//! to_person}`; the file's bytes follow as they are, any size (a frame envelope's 64 MiB limit does
//! not apply), and one `Res {path, bytes}` answers once they are written and checked. A file keeps
//! its own name, as `<sha256>/<name>`: one for a call in `<home>/mesh/inbox/`, removed a day later;
//! one for the person in `<home>/mesh/received/`, kept until the app moves it, and told to the app
//! as `mesh.file.received`. Bytes, not records.

use crate::service::Mesh;
use cortex_protocol::codec::{read_message, write_message};
use cortex_protocol::contracts::mesh::{FileReceived, FileSent, INBOX_DIR, RECEIVED_DIR, topics};
use cortex_protocol::{Message, RpcError, codes};
use iroh::endpoint::{RecvStream, SendStream};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// A file in the inbox (and a file that never finished arriving) is removed after this long.
const KEEP: Duration = Duration::from_secs(24 * 3600);
/// The longest name a file keeps, in bytes (what file systems hold).
const NAME_BYTES: usize = 255;

pub fn inbox(home: &Path) -> PathBuf {
    home.join(INBOX_DIR)
}

/// Where the person's files arrive.
pub fn received(home: &Path) -> PathBuf {
    home.join(RECEIVED_DIR)
}

/// The name a file keeps here: the last part of the name it was sent with, without control
/// characters and with `-` for a colon (on Windows `C:name` would name a place on a drive, and
/// `name:x` a stream), at most [`NAME_BYTES`] (its extension kept); `file` when nothing is left.
fn kept_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last.chars().filter(|c| !c.is_control()).map(|c| if c == ':' { '-' } else { c }).collect();
    let clean = clean.trim();
    if clean.is_empty() || clean == "." || clean == ".." {
        return "file".to_owned();
    }
    if clean.len() <= NAME_BYTES {
        return clean.to_owned();
    }
    let extension = Path::new(clean).extension().and_then(|ext| ext.to_str()).filter(|ext| ext.len() <= 16).map(|ext| format!(".{ext}")).unwrap_or_default();
    let stem = &clean[..clean.len() - extension.len()];
    let mut cut = NAME_BYTES - extension.len();
    while !stem.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}{extension}", &stem[..cut])
}

impl Mesh {
    /// Whether every file a lent call of `method` names ([`crate::Lent::file_params`], a string or
    /// a list of strings) is one of the app's keys ([`crate::Lent::is_key`]) or a file a member
    /// sent here. A method that names no files passes.
    pub fn lent_paths_ok(&self, method: &str, params: &Value) -> bool {
        let Some(lent) = self.lent_of(method) else { return true };
        if lent.file_params.is_empty() {
            return true;
        }
        let inbox = std::fs::canonicalize(inbox(&self.home)).unwrap_or_else(|_| inbox(&self.home));
        let fits = |given: &str| {
            let given = given.trim();
            lent.is_key.is_some_and(|is_key| is_key(given)) || std::fs::canonicalize(given).is_ok_and(|path| path.starts_with(&inbox))
        };
        lent.file_params.iter().filter_map(|param| params.get(param)).all(|value| match value {
            Value::String(given) => fits(given),
            Value::Array(list) => list.iter().all(|item| item.as_str().is_some_and(fits)),
            Value::Null => true,
            _ => false,
        })
    }
}

/// The serving side: the stream's bytes from member `node` into the inbox, or into the received
/// folder when they are for the person, checked against the hash it named.
pub async fn receive(mesh: &Mesh, node: &str, params: &Value, send: &mut SendStream, recv: &mut RecvStream) -> Result<(), String> {
    let answer = |outcome: Result<Value, RpcError>| match outcome {
        Ok(result) => Message::Res { id: 1, ok: true, result: Some(result), error: None },
        Err(error) => Message::Res { id: 1, ok: false, result: None, error: Some(error) },
    };
    let name = kept_name(params.get("name").and_then(Value::as_str).unwrap_or_default());
    let bytes = params.get("bytes").and_then(Value::as_u64).unwrap_or(0);
    let to_person = params.get("to_person").and_then(Value::as_bool).unwrap_or(false);
    let expected = params.get("sha256").and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        let _ = write_message(send, &answer(Err(RpcError::invalid_params("`sha256` is the file's hash, hex")))).await;
        return Ok(());
    }
    let dir = if to_person { received(&mesh.home) } else { inbox(&mesh.home) };
    let _ = std::fs::create_dir_all(&dir);
    sweep(&dir, !to_person);
    let folder = dir.join(&expected);
    let path = folder.join(&name);
    let partial = dir.join(format!("{expected}.part"));
    let outcome = async {
        let mut file = tokio::fs::File::create(&partial).await.map_err(|e| format!("cannot write the file here: {e}"))?;
        let mut hasher = Sha256::new();
        let mut left = bytes;
        let mut chunk = vec![0u8; 256 * 1024];
        while left > 0 {
            let want = chunk.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            let read = recv.read(&mut chunk[..want]).await.map_err(|e| format!("the file stopped arriving: {e}"))?;
            let Some(read) = read.filter(|read| *read > 0) else { return Err("the file stopped arriving before its end".to_owned()) };
            hasher.update(&chunk[..read]);
            file.write_all(&chunk[..read]).await.map_err(|e| format!("cannot write the file here: {e}"))?;
            left -= read as u64;
        }
        file.flush().await.map_err(|e| e.to_string())?;
        let got = hex::encode(hasher.finalize());
        if got != expected {
            return Err("the file arrived changed; send it again".to_owned());
        }
        tokio::fs::create_dir_all(&folder).await.map_err(|e| format!("cannot write the file here: {e}"))?;
        tokio::fs::rename(&partial, &path).await.map_err(|e| e.to_string())?;
        Ok::<(), String>(())
    }
    .await;
    if outcome.is_ok()
        && to_person
        && let Ok(ctx) = mesh.ctx()
    {
        let member_name = mesh.member(node).map(|member| member.name).unwrap_or_default();
        let told = FileReceived { member: node.to_owned(), member_name, name: name.clone(), path: path.to_string_lossy().into_owned(), bytes };
        ctx.publish(topics::FILE_RECEIVED, serde_json::to_value(told).unwrap_or(Value::Null));
    }
    let message = match outcome {
        Ok(()) => answer(Ok(json!({ "path": path.to_string_lossy(), "bytes": bytes }))),
        Err(why) => {
            let _ = std::fs::remove_file(&partial);
            answer(Err(RpcError::new(codes::UNAVAILABLE, why).retryable()))
        }
    };
    write_message(send, &message).await.map_err(|e| e.to_string())
}

/// What is older than a day goes: everything in the inbox (`all`), only files that never finished
/// arriving in the received folder.
fn sweep(dir: &Path, all: bool) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if !all && path.extension().is_none_or(|ext| ext != "part") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let old = meta.modified().ok().and_then(|modified| modified.elapsed().ok()).is_some_and(|age| age > KEEP);
        if old {
            let _ = if meta.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        }
    }
}

impl Mesh {
    /// One file to a member's inbox, as a stream; `to_person`: to the person there instead.
    pub async fn file_send(&self, node: &str, path: &str, to_person: bool) -> Result<FileSent, RpcError> {
        let (connection, _used) = self.reach(node).await?;
        let source = PathBuf::from(path);
        let meta = tokio::fs::metadata(&source).await.map_err(|_| RpcError::not_found(format!("{path} is not on this computer")))?;
        let hash = {
            let source = source.clone();
            tokio::task::spawn_blocking(move || -> Result<String, String> {
                use std::io::Read;
                let mut file = std::fs::File::open(&source).map_err(|e| e.to_string())?;
                let mut hasher = Sha256::new();
                let mut chunk = vec![0u8; 256 * 1024];
                loop {
                    let read = file.read(&mut chunk).map_err(|e| e.to_string())?;
                    if read == 0 {
                        break;
                    }
                    hasher.update(&chunk[..read]);
                }
                Ok(hex::encode(hasher.finalize()))
            })
            .await
            .map_err(|e| RpcError::internal(e.to_string()))?
            .map_err(RpcError::internal)?
        };
        let (mut send, mut recv) = connection.open_bi().await.map_err(|e| RpcError::new(codes::UNAVAILABLE, format!("cannot open a stream to the member: {e}")).retryable())?;
        let name = source.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let mut put = json!({ "name": name, "bytes": meta.len(), "sha256": hash });
        if to_person {
            put["to_person"] = json!(true);
        }
        let request = Message::Req { id: 1, method: "mesh.file.put".to_owned(), params: put };
        write_message(&mut send, &request).await.map_err(|e| RpcError::new(codes::UNAVAILABLE, e.to_string()).retryable())?;
        let mut file = tokio::fs::File::open(&source).await.map_err(|e| RpcError::internal(e.to_string()))?;
        let mut chunk = vec![0u8; 256 * 1024];
        loop {
            let read = file.read(&mut chunk).await.map_err(|e| RpcError::internal(e.to_string()))?;
            if read == 0 {
                break;
            }
            send.write_all(&chunk[..read]).await.map_err(|e| RpcError::new(codes::CONNECTION_CLOSED, format!("the member stopped taking the file: {e}")).retryable())?;
        }
        let _ = send.finish();
        match read_message(&mut recv).await {
            Ok(Some(Message::Res { ok: true, result, .. })) => serde_json::from_value(result.unwrap_or(Value::Null)).map_err(|e| RpcError::internal(e.to_string())),
            Ok(Some(Message::Res { error, .. })) => Err(error.unwrap_or_else(|| RpcError::internal("the member refused the file"))),
            _ => Err(RpcError::new(codes::CONNECTION_CLOSED, "the member closed the stream").retryable()),
        }
    }
}
