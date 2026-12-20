mod files;
mod inbox;
mod index;
mod queue;
use anyhow::{anyhow, ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
pub use index::*;
use linkidrive_crypto::Key;
use linkidrive_storage::Store;
use linkidrive_telegram::{formatted, id, kind, Td};
pub use queue::Job;
use serde_json::{json, Value as V};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
};
pub type Emit = Arc<dyn Fn(&str, V) + Send + Sync>;
pub struct Vault {
    pub td: Td,
    pub chat: i64,
    pub key: Key,
    pub db: Store,
    pub dir: PathBuf,
    pub index: Mutex<Index>,
    sync_lock: tokio::sync::Mutex<()>,
    pub jobs: Mutex<Vec<Job>>,
    pub limit: AtomicUsize,
    pub emit: Emit,
    pub live: AtomicBool,
    pub premium: bool,
}
impl Vault {
    pub fn open(
        td: Td,
        chat: i64,
        key: Key,
        dir: PathBuf,
        emit: Emit,
        premium: bool,
    ) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&dir)?;
        let db = Store::open(&dir.join("index.sqlite"), key.clone())?;
        let mut index = Index {
            log: db.list("events")?.into_iter().collect(),
            ..Default::default()
        };
        index.rebuild();
        let mut jobs = db.list::<Job>("jobs")?;
        for j in &jobs {
            if j.status == "cancelled" || (j.upload && index.items.contains_key(&j.item.id)) {
                db.remove("jobs", &j.id)?;
            }
        }
        jobs.retain(|j| {
            j.status != "cancelled" && (!j.upload || !index.items.contains_key(&j.item.id))
        });
        for j in &mut jobs {
            if matches!(j.status.as_str(), "active" | "waiting" | "committing") {
                j.status = "queued".into()
            }
            j.restore_progress();
            j.speed = 0;
        }
        Ok(Arc::new(Self {
            td,
            chat,
            key,
            db,
            dir,
            index: Mutex::new(index),
            sync_lock: Default::default(),
            jobs: Mutex::new(jobs),
            limit: AtomicUsize::new(2),
            emit,
            live: AtomicBool::new(true),
            premium,
        }))
    }
    fn aad(&self) -> String {
        format!("ld1/event/{}", self.chat)
    }
    fn record(&self, n: i64, event: Event) -> Result<()> {
        self.db.save("events", &n.to_string(), &(n, &event))?;
        self.index.lock().unwrap().insert(n, event);
        Ok(())
    }
    pub async fn commit(&self, event: Event) -> Result<()> {
        ensure!(self.live.load(Ordering::Acquire), "CLOSED");
        self.index.lock().unwrap().validate(&event)?;
        let bytes = self.key.seal(&self.aad(), &serde_json::to_vec(&event)?)?;
        ensure!(bytes.len() <= 16 * 1024 * 1024, "SIZE");
        let n = if bytes.len() < 2900 {
            let text = format!("LD1:{}", STANDARD.encode(&bytes));
            self.td
                .send(
                    self.chat,
                    json!({"@type":"inputMessageText","text":formatted(&text)}),
                    |_| true,
                )
                .await?
        } else {
            let tmp = tempfile::Builder::new()
                .suffix(".ld")
                .tempfile_in(&self.dir)?;
            tokio::fs::write(tmp.path(), bytes).await?;
            self.td
                .doc(self.chat, tmp.path(), "LD1:manifest", |_| true)
                .await?
        };
        self.record(n, event)?;
        (self.emit)("index", V::Null);
        Ok(())
    }
    async fn decode(&self, m: &V) -> Result<Option<Event>> {
        let c = &m["content"];
        let bytes = if kind(c) == "messageText" {
            let Some(s) = c["text"]["text"]
                .as_str()
                .and_then(|s| s.strip_prefix("LD1:"))
            else {
                return Ok(None);
            };
            STANDARD.decode(s).map_err(|_| anyhow!("INTEGRITY"))?
        } else if kind(c) == "messageDocument" && c["caption"]["text"] == "LD1:manifest" {
            let (fid, path) = self.td.download(m, 16 * 1024 * 1024, |_| true).await?;
            let bytes = tokio::fs::read(path).await;
            self.td.forget(fid).await;
            bytes?
        } else {
            return Ok(None);
        };
        Ok(Some(
            serde_json::from_slice(&self.key.open(&self.aad(), &bytes)?)
                .map_err(|_| anyhow!("INTEGRITY"))?,
        ))
    }
    pub async fn sync(self: &Arc<Self>) -> Result<()> {
        let _guard = self.sync_lock.lock().await;
        let cursor = self
            .db
            .list::<i64>("cursor_with_inbox")?
            .first()
            .copied()
            .unwrap_or_default();
        let (mut from, mut high, mut changed) = (0, cursor, false);
        let mut damaged = false;
        let mut batch = Vec::new();
        let mut imports = Vec::new();
        'pages: loop {
            ensure!(self.live.load(Ordering::Acquire), "CLOSED");
            let page=self.td.call(json!({"@type":"getChatHistory","chat_id":self.chat,"limit":100,"offset":0,"from_message_id":from,"only_local":false})).await?;
            let start = from;
            for m in page["messages"]
                .as_array()
                .ok_or_else(|| anyhow!("HISTORY"))?
            {
                let n = id(&m["id"])?;
                if n <= cursor {
                    break 'pages;
                }
                if n == start {
                    continue;
                }
                from = n;
                if !m["sending_state"].is_null() {
                    continue;
                }
                high = high.max(n);
                if self.index.lock().unwrap().log.contains_key(&n) {
                    continue;
                }
                match self.decode(m).await {
                    Ok(Some(event)) => {
                        batch.push((n, event));
                        changed = true
                    }
                    Ok(None) => {
                        if let Some(job) = inbox::candidate(m, self.premium) {
                            imports.push(job)
                        }
                    }
                    Err(e) if e.to_string() == "INTEGRITY" => damaged = true,
                    Err(e) => return Err(e),
                }
            }
            if from == start {
                break;
            }
        }
        if changed {
            for (n, e) in &batch {
                self.db.save("events", &n.to_string(), &(*n, e))?
            }
            let mut index = self.index.lock().unwrap();
            index.log.extend(batch);
            index.rebuild();
        }
        ensure!(self.index.lock().unwrap().ready, "RECOVERY");
        if changed {
            (self.emit)("index", V::Null)
        }
        if damaged {
            (self.emit)("warning", json!("INTEGRITY"));
        } else {
            self.import(imports)?;
            self.db.save("cursor_with_inbox", "last", &high)?
        }
        Ok(())
    }
    pub fn start(self: &Arc<Self>) {
        let mut changes = self.td.changes();
        let vault = Arc::downgrade(self);
        tokio::spawn(async move {
            loop {
                let chat = changes.recv().await;
                let Some(v) = vault.upgrade() else { break };
                if !v.live.load(Ordering::Acquire) {
                    break;
                }
                if chat.is_err() || chat.ok() == Some(v.chat) {
                    tokio::time::sleep(std::time::Duration::from_millis(650)).await;
                    while changes.try_recv().is_ok() {}
                    if let Err(e) = v.sync().await {
                        (v.emit)("warning", json!(e.to_string()))
                    }
                }
            }
        });
    }
    pub fn list(&self) -> V {
        let index = self.index.lock().unwrap();
        V::Array(index.items.values().map(|i|json!({"id":i.id,"name":i.name,"size":i.size,"date":i.date,"parent":i.parent,"favorite":i.favorite,"folder":i.folder,"parts":i.parts.len()})).collect())
    }
}
