mod auth;
mod channel;
mod config;

use anyhow::{anyhow, bail, ensure, Result};
use linkidrive_crypto::Key;
use linkidrive_storage::{save_secret, secret};
use linkidrive_telegram::{id, kind, Td};
use linkidrive_transfer::{Emit, Event, Item, Vault};
use serde_json::{json, Value as V};
use std::{
    path::PathBuf,
    sync::{atomic::Ordering, Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;
const DESCRIPTION: &str = "LinkiDrive · LinkiApps · LD1";
pub struct Drive {
    td: Td,
    dir: PathBuf,
    emit: Emit,
    vault: Mutex<Option<Arc<Vault>>>,

    guard: tokio::sync::Mutex<()>,
}
fn field<'a>(v: &'a V, k: &str) -> Result<&'a str> {
    v[k].as_str().ok_or_else(|| anyhow!("INPUT"))
}
impl Drive {
    async fn proxy_mode(&self, args: V) -> Result<V> {
        if let Some(enabled) = args["enabled"].as_bool() {
            self.td.configure_proxy(enabled).await?;
            std::fs::write(
                self.dir.join("connection"),
                if enabled { "ws" } else { "direct" },
            )?;
        }
        Ok(json!(self.td.proxy_enabled().await))
    }

    pub fn new(lib: PathBuf, dir: PathBuf, emit: Emit) -> Result<Self> {
        let td = Td::load(&lib)?;
        let mut auth = td.auth();
        let notify = emit.clone();
        tokio::spawn(async move {
            while auth.changed().await.is_ok() {
                notify("auth", V::Null)
            }
        });
        Ok(Self {
            td,
            dir,
            emit,
            vault: Mutex::new(None),

            guard: Default::default(),
        })
    }
    fn current(&self) -> Result<Arc<Vault>> {
        self.vault
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| anyhow!("LOCKED"))
    }
    pub async fn run(&self, op: &str, a: V) -> Result<V> {
        match op {
            "proxy" => return self.proxy_mode(a).await,
            "state" | "login" | "logout" | "create" | "restore" => {
                let _lock = self.guard.lock().await;
                return self.authorize(op, a).await;
            }
            #[cfg(target_os = "android")]
            "native_handshake" => {
                let v = self
                    .td
                    .call(json!({"@type":"getOption","name":"version"}))
                    .await?;
                ensure!(v["value"] == "1.8.72", "TD_VERSION");
                return Ok(V::Null);
            }
            "close" => {
                if let Ok(v) = self.current() {
                    v.live.store(false, Ordering::Release)
                }
                let mut rx = self.td.auth();
                self.td.call(json!({"@type":"close"})).await?;
                rx.wait_for(|v| kind(v) == "authorizationStateClosed")
                    .await?;
                return Ok(V::Null);
            }
            _ => (),
        }
        let v = self.current()?;
        ensure!(
            kind(&self.td.auth().borrow()) == "authorizationStateReady",
            "LOCKED"
        );
        let ids = || -> Result<Vec<String>> {
            let list: Vec<String> = serde_json::from_value(a["ids"].clone())?;
            ensure!(
                !list.is_empty() && !list.iter().any(String::is_empty),
                "INPUT"
            );
            Ok(list)
        };
        let name = || field(&a, "name").map(|s| s.trim().to_owned());
        match op {
            #[cfg(target_os = "android")]
            "android_exports" => {
                let downloads = v.dir.join("downloads");
                std::fs::create_dir_all(&downloads)?;
                return Ok(json!(downloads));
            }
            "list" => return Ok(v.list()),
            "queue" => return Ok(v.queue()),
            "sync" => v.sync().await?,
            "backup" => return Ok(json!(v.key.export())),
            "folder" => {
                v.commit(Event::Put(Item {
                    id: Uuid::new_v4().to_string(),
                    parent: field(&a, "parent")?.into(),
                    name: name()?,
                    folder: true,
                    size: 0,
                    chunk: 0,
                    date: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64,
                    favorite: false,
                    parts: vec![],
                }))
                .await?
            }
            "rename" => {
                v.commit(Event::Rename(field(&a, "id")?.into(), name()?))
                    .await?
            }
            "move" => {
                v.commit(Event::Move(ids()?, field(&a, "parent")?.into()))
                    .await?
            }
            "star" => v.commit(Event::Star(ids()?, a["on"] == true)).await?,
            "delete" => {
                let (all, parts) = {
                    let idx = v.index.lock().unwrap();
                    let all = idx.descendants(ids()?);
                    let parts = all
                        .iter()
                        .filter_map(|s| idx.items.get(s))
                        .flat_map(|i| i.parts.iter().copied())
                        .collect::<Vec<_>>();
                    (all, parts)
                };
                v.commit(Event::Delete(all)).await?;
                for batch in parts.chunks(100) {
                    if self.td.call(json!({"@type":"deleteMessages","chat_id":v.chat,"message_ids":batch,"revoke":true})).await.is_err(){(self.emit)("warning",json!("ORPHAN"));break}
                }
            }
            "preview" => return Ok(json!(v.preview(field(&a, "id")?).await?)),
            "limit" => {
                v.limit.store(
                    a["count"].as_u64().unwrap_or(2).clamp(1, 6) as usize,
                    Ordering::Relaxed,
                );
                v.schedule()
            }
            "upload" => {
                for path in serde_json::from_value::<Vec<PathBuf>>(a["paths"].clone())? {
                    v.upload(path, field(&a, "parent")?.into())?
                }
            }
            "download" => {
                for item in ids()? {
                    v.download(&item, field(&a, "dir")?.into())?
                }
            }
            "control" => v.control(field(&a, "id")?, field(&a, "action")?)?,
            _ => bail!("INPUT"),
        }
        Ok(V::Null)
    }
}
