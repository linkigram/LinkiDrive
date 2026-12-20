use super::*;
use std::collections::HashSet;

// Ordinary Telegram attachments are input only. Only a normal encrypted
// Event::Put is authoritative, so old clients can still read imported files.
fn attachment(m: &V) -> Option<(&V, &str, &str)> {
    let c = &m["content"];
    if !m["sending_state"].is_null()
        || !m["scheduling_state"].is_null()
        || !m["self_destruct_type"].is_null()
        || c["is_secret"] == true
        || matches!(c["caption"]["text"].as_str(), Some("LD1" | "LD1:manifest"))
    {
        return None;
    }
    let (key, ext) = match kind(c) {
        "messageDocument" => ("document", "bin"),
        "messageAudio" => ("audio", "mp3"),
        "messageVideo" => ("video", "mp4"),
        "messageAnimation" => ("animation", "mp4"),
        "messagePhoto" => {
            let size = c["photo"]["sizes"].as_array()?.iter().max_by_key(|s| {
                s["width"]
                    .as_u64()
                    .unwrap_or(0)
                    .saturating_mul(s["height"].as_u64().unwrap_or(0))
            })?;
            return Some((&size["photo"], "", "jpg"));
        }
        _ => return None,
    };
    Some((
        &c[key][key],
        c[key]["file_name"].as_str().unwrap_or(""),
        ext,
    ))
}

pub(super) fn candidate(m: &V, premium: bool) -> Option<Job> {
    let (f, name, ext) = attachment(m)?;
    let n = m["id"].as_i64().filter(|n| *n > 0)?;
    let unique = f["remote"]["unique_id"]
        .as_str()
        .filter(|v| !v.is_empty())?;
    let size = f["size"].as_u64()?;
    if size > 4u64 << 30 {
        return None;
    }
    let item = Item {
        id: format!("telegram-{n}"),
        parent: String::new(),
        name: if valid_name(name) {
            name.to_owned()
        } else {
            format!("Telegram-{n}.{ext}")
        },
        date: m["date"].as_i64()?,
        folder: false,
        favorite: false,
        size,
        chunk: if premium { 256 << 20 } else { 128 << 20 },
        parts: vec![],
    };
    let mut job = Job::new(item, PathBuf::new(), true);
    job.source = Some((n, unique.into()));
    Some(job)
}

impl Vault {
    pub(super) fn import(self: &Arc<Self>, jobs: Vec<Job>) -> Result<()> {
        if jobs.is_empty() {
            return Ok(());
        }
        // Include tombstones so a deleted file doesn't come back on a new device.
        let mut known = known_ids(&self.index.lock().unwrap());
        known.extend(self.jobs.lock().unwrap().iter().map(|j| j.item.id.clone()));
        for job in jobs.into_iter().rev() {
            if known.insert(job.item.id.clone()) {
                self.enqueue(job)?;
            }
        }
        Ok(())
    }

    pub(super) async fn source_file(
        &self,
        j: &Job,
        n: i64,
        unique: &str,
    ) -> Result<(i64, PathBuf)> {
        let m = self.message(n).await?;
        let (f, _, _) = attachment(&m).ok_or_else(|| anyhow!("CHANGED"))?;
        ensure!(
            f["remote"]["unique_id"] == unique && f["size"] == j.item.size,
            "CHANGED"
        );
        self.td
            .download_file(f, j.item.size, |_| {
                self.live.load(Ordering::Acquire)
                    && self
                        .jobs
                        .lock()
                        .unwrap()
                        .iter()
                        .any(|active| active.id == j.id && active.status == "active")
            })
            .await
    }
}
fn known_ids(index: &Index) -> HashSet<String> {
    index
        .log
        .values()
        .filter_map(|e| match e {
            Event::Put(i) if i.id.starts_with("telegram-") => Some(i.id.clone()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn document() -> V {
        json!({"id":123,"date":100,"content":{"@type":"messageDocument","document":{
            "file_name":"example.txt","document":{"size":32,"remote":{"unique_id":"fixture"}}}}})
    }
    #[test]
    fn imports_once_even_after_restore_and_delete() {
        let a = candidate(&document(), false).unwrap();
        let b = candidate(&document(), true).unwrap();
        assert_eq!(a.item.id, b.item.id);
        assert_eq!(a.item.name, "example.txt");
        let mut idx = Index::default();
        idx.insert(1, Event::Init);
        idx.insert(2, Event::Put(a.item.clone()));
        idx.insert(3, Event::Put(b.item.clone()));
        assert_eq!(idx.items.len(), 1);
        idx.insert(4, Event::Delete(vec![a.item.id.clone()]));
        idx.rebuild();
        assert!(idx.items.is_empty() && known_ids(&idx).contains(&a.item.id));
    }
    #[test]
    fn filters_internal_parts_unsafe_names_and_pending_sends() {
        let mut m = document();
        m["content"]["document"]["file_name"] = json!("../bad");
        assert!(valid_name(&candidate(&m, false).unwrap().item.name));
        for tag in ["LD1", "LD1:manifest"] {
            m["content"]["caption"] = json!({"text":tag});
            assert!(candidate(&m, false).is_none());
        }
        m["content"]["caption"] = V::Null;
        m["sending_state"] = json!({});
        assert!(candidate(&m, false).is_none());
    }
}
