mod proxy;
use anyhow::{anyhow, bail, ensure, Result};
use libloading::Library;
use serde_json::{json, Value as V};
use std::{
    collections::HashMap,
    ffi::{c_char, CStr, CString},
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::{broadcast, oneshot, watch};
use tokio::time::timeout;
type SendFn = unsafe extern "C" fn(i32, *const c_char);
type Receive = unsafe extern "C" fn(f64) -> *const c_char;
type Execute = unsafe extern "C" fn(*const c_char) -> *const c_char;
struct Inner {
    receiver: Mutex<Option<std::thread::JoinHandle<()>>>,
    route: tokio::sync::Mutex<proxy::Route>,
    id: i32,
    send: SendFn,
    serial: AtomicU64,
    pending: Mutex<HashMap<u64, oneshot::Sender<V>>>,
    auth: watch::Sender<V>,
    changes: broadcast::Sender<i64>,
    updates: broadcast::Sender<V>,
}
#[derive(Clone)]
pub struct Td(Arc<Inner>);
pub fn id(v: &V) -> Result<i64> {
    v.as_i64().ok_or_else(|| anyhow!("TD_ID"))
}
pub fn kind(v: &V) -> &str {
    v["@type"].as_str().unwrap_or_default()
}
pub fn formatted(s: &str) -> V {
    json!({"@type":"formattedText","text":s,"entities":[]})
}
impl Td {
    // TDLib has a process-wide receive queue. Only one reader owns it.
    pub fn load(path: &Path) -> Result<Self> {
        ensure!(path.is_absolute(), "TD_PATH");
        unsafe {
            #[cfg(windows)]
            let library =
                Library::from(libloading::os::windows::Library::load_with_flags(path, 8)?);
            #[cfg(not(windows))]
            let library = Library::new(path)?;
            let lib = Box::leak(Box::new(library));
            let create = *lib.get::<unsafe extern "C" fn() -> i32>(b"td_create_client_id")?;
            let send = *lib.get::<SendFn>(b"td_send")?;
            let receive = *lib.get::<Receive>(b"td_receive")?;
            let execute = *lib.get::<Execute>(b"td_execute")?;
            execute(c"{\"@type\":\"setLogVerbosityLevel\",\"new_verbosity_level\":0}".as_ptr());
            let inner = Arc::new(Inner {
                route: Default::default(),
                receiver: Mutex::default(),
                id: create(),
                send,
                serial: AtomicU64::new(1),
                pending: Mutex::default(),
                auth: watch::channel(V::Null).0,
                changes: broadcast::channel(128).0,
                updates: broadcast::channel(2048).0,
            });
            let reader = inner.clone();
            let receiver = std::thread::spawn(move || loop {
                let ptr = receive(10.);
                if ptr.is_null() {
                    continue;
                }
                // Copy while the pointer returned by td_receive is valid.
                if let Ok(v) = serde_json::from_slice::<V>(CStr::from_ptr(ptr).to_bytes()) {
                    if v["@client_id"] != reader.id {
                        continue;
                    }
                    if let Some(n) = v["@extra"].as_u64() {
                        if let Some(tx) = reader.pending.lock().unwrap().remove(&n) {
                            let _ = tx.send(v);
                        }
                        continue;
                    }
                    match kind(&v) {
                        "updateAuthorizationState" => {
                            reader.auth.send_replace(v["authorization_state"].clone());
                            if kind(&v["authorization_state"]) == "authorizationStateClosed" {
                                break;
                            }
                        }
                        "updateNewMessage" => {
                            if let Some(chat) = v["message"]["chat_id"].as_i64() {
                                let _ = reader.changes.send(chat);
                            }
                        }
                        "updateMessageSendSucceeded" | "updateMessageSendFailed" | "updateFile" => {
                            let _ = reader.updates.send(v);
                        }
                        _ => (),
                    }
                }
            });
            *inner.receiver.lock().unwrap() = Some(receiver);
            let td = Self(inner);
            td.dispatch(json!({"@type":"getOption","name":"version"}))?;
            Ok(td)
        }
    }
    // The close reply only confirms acceptance. Wait for TDLib's final
    // authorization update and for the native receive loop to return.
    pub async fn shutdown(&self) -> Result<()> {
        let mut rx = self.auth();
        if kind(&rx.borrow()) != "authorizationStateClosed" {
            self.call(json!({"@type":"close"})).await?;
            timeout(
                Duration::from_secs(10),
                rx.wait_for(|v| kind(v) == "authorizationStateClosed"),
            )
            .await??;
        }
        let receiver = self.0.receiver.lock().unwrap().take();
        if let Some(thread) = receiver {
            thread.join().map_err(|_| anyhow!("TD_RECEIVER"))?;
        }
        Ok(())
    }
    fn dispatch(&self, v: V) -> Result<()> {
        let raw = CString::new(v.to_string())?;
        unsafe { (self.0.send)(self.0.id, raw.as_ptr()) };
        Ok(())
    }
    pub fn auth(&self) -> watch::Receiver<V> {
        self.0.auth.subscribe()
    }
    pub fn changes(&self) -> broadcast::Receiver<i64> {
        self.0.changes.subscribe()
    }
    pub async fn call(&self, mut req: V) -> Result<V> {
        let n = self.0.serial.fetch_add(1, Ordering::Relaxed);
        req["@extra"] = json!(n);
        let (tx, rx) = oneshot::channel();
        self.0.pending.lock().unwrap().insert(n, tx);
        let method = kind(&req).to_owned();
        self.dispatch(req)?;
        let result = timeout(Duration::from_secs(120), rx).await;
        self.0.pending.lock().unwrap().remove(&n);
        let v = result.map_err(|_| anyhow!("TIMEOUT"))??;
        if kind(&v) == "error" {
            if v["code"] == 400 {
                let msg = v["message"]
                    .as_str()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if msg.contains("lock") || msg.contains("already in use") {
                    bail!("SESSION_BUSY")
                }
                if td_error(&v).to_string() == "TD_400" {
                    bail!("TD_400/{method}")
                }
            }
            return Err(td_error(&v));
        }
        Ok(v)
    }
    pub async fn send(&self, chat: i64, content: V, progress: impl Fn(u64) -> bool) -> Result<i64> {
        let mut updates = self.0.updates.subscribe();
        let m=self.call(json!({"@type":"sendMessage","chat_id":chat,"input_message_content":content,"options":{"@type":"messageSendOptions","disable_notification":true}})).await?;
        let old = id(&m["id"])?;
        if m["sending_state"].is_null() {
            return Ok(old);
        }
        let file = &m["content"]["document"]["document"]["id"];
        let mut sent = 0;
        let started = std::time::Instant::now();
        loop {
            if !progress(sent) || started.elapsed() > Duration::from_secs(3600) {
                self.call(json!({"@type":"deleteMessages","chat_id":chat,"message_ids":[old],"revoke":true})).await?;
                bail!("INTERRUPTED")
            }
            match timeout(Duration::from_millis(400), updates.recv()).await {
                Ok(Ok(v)) if v["old_message_id"] == old && v["message"]["chat_id"] == chat => {
                    if kind(&v) == "updateMessageSendFailed" {
                        return Err(td_error(&v["error"]));
                    }
                    return id(&v["message"]["id"]);
                }
                Ok(Ok(v)) if !file.is_null() && v["file"]["id"] == *file => {
                    sent = v["file"]["remote"]["uploaded_size"].as_u64().unwrap_or(0)
                }
                Ok(Err(_)) => bail!("UPDATES_LOST"),
                _ => (),
            }
        }
    }
    pub async fn doc(
        &self,
        chat: i64,
        path: &Path,
        tag: &str,
        progress: impl Fn(u64) -> bool,
    ) -> Result<i64> {
        self.send(chat,json!({"@type":"inputMessageDocument","document":{"@type":"inputDocument","disable_content_type_detection":true,"document":{"@type":"inputFileLocal","path":path}},"caption":formatted(tag)}),progress).await
    }
    pub async fn download(
        &self,
        m: &V,
        max: u64,
        progress: impl Fn(u64) -> bool,
    ) -> Result<(i64, std::path::PathBuf)> {
        self.download_file(&m["content"]["document"]["document"], max, progress)
            .await
    }
    pub async fn download_file(
        &self,
        f: &V,
        max: u64,
        progress: impl Fn(u64) -> bool,
    ) -> Result<(i64, std::path::PathBuf)> {
        let fid = id(&f["id"])?;
        ensure!(f["size"].as_u64().is_some_and(|s| s <= max), "SIZE");
        let mut updates = self.0.updates.subscribe();
        let mut file = self
            .call(json!({"@type":"downloadFile","file_id":fid,"priority":16,"synchronous":false}))
            .await?;
        let start = std::time::Instant::now();
        loop {
            let local = &file["local"];
            if !progress(local["downloaded_size"].as_u64().unwrap_or(0))
                || start.elapsed() > Duration::from_secs(3600)
            {
                self.call(json!({"@type":"cancelDownloadFile","file_id":fid}))
                    .await?;
                bail!("INTERRUPTED")
            }
            if local["is_downloading_completed"] == true {
                return Ok((
                    fid,
                    local["path"]
                        .as_str()
                        .ok_or_else(|| anyhow!("PATH"))?
                        .into(),
                ));
            }
            ensure!(local["is_downloading_active"] == true, "NETWORK");
            match timeout(Duration::from_millis(500), updates.recv()).await {
                Ok(Ok(v)) if v["file"]["id"] == fid => file = v["file"].clone(),
                Ok(Err(_)) => bail!("UPDATES_LOST"),
                _ => (),
            }
        }
    }
    pub async fn forget(&self, fid: i64) {
        let _ = self.call(json!({"@type":"deleteFile","file_id":fid})).await;
    }
}
fn td_error(v: &V) -> anyhow::Error {
    let msg = v["message"].as_str().unwrap_or("");
    if v["code"] == 404 {
        return anyhow!("TD_404");
    }
    if v["code"] == 429 || msg.contains("FLOOD_WAIT") {
        let secs = msg
            .split(|c: char| !c.is_ascii_digit())
            .find_map(|s| s.parse::<u64>().ok())
            .unwrap_or(60);
        return anyhow!("FLOOD_WAIT_{secs}");
    }
    if msg.len() < 64 && msg.chars().all(|c| c.is_ascii_uppercase() || c == '_') && !msg.is_empty()
    {
        return anyhow!("{msg}");
    }
    anyhow!("TD_{}", v["code"])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn native_handshake() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../src-tauri/native")
            .join(if cfg!(windows) {
                "tdjson.dll"
            } else {
                "libtdjson.so"
            });
        if !path.exists() && std::env::var_os("CI").is_none() {
            return Ok(());
        }
        let td = Td::load(&path)?;
        let version = td
            .call(json!({"@type":"getOption","name":"version"}))
            .await?;
        assert_eq!(version["value"], "1.8.72");
        let mut rx = td.auth();
        timeout(
            Duration::from_secs(10),
            rx.wait_for(|v| kind(v) == "authorizationStateWaitTdlibParameters"),
        )
        .await??;
        td.shutdown().await?;
        Ok(())
    }
}
