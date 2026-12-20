use super::*;
use std::path::Path;

// Before 0.1.0 stored an explicit binding, the account and chat were already
// part of the encrypted index directory name. Never infer them across users.
fn previous(dir: &Path, uid: i64, saved: Option<String>) -> Result<Option<i64>> {
    if let Some(s) = saved {
        let n = s
            .parse::<i64>()
            .ok()
            .filter(|n| *n < 0)
            .ok_or_else(|| anyhow!("CHANNEL_UNAVAILABLE"))?;
        return Ok(Some(n));
    }
    let prefix = format!("vault-{uid}-");
    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let e = entry?;
        if !e.file_type()?.is_dir() || !e.path().join("index.sqlite").is_file() {
            continue;
        }
        if let Some(n) = e
            .file_name()
            .to_string_lossy()
            .strip_prefix(&prefix)
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|n| *n < 0)
        {
            candidates.push(n)
        }
    }
    ensure!(candidates.len() < 2, "MULTIPLE_CHANNELS");
    Ok(candidates.pop())
}
impl Drive {
    async fn verify_channel(&self, c: &V, known: bool) -> Result<bool> {
        if c["type"]["is_channel"] != true || (!known && c["title"] != "LinkiDrive") {
            return Ok(false);
        }
        let group = &c["type"]["supergroup_id"];
        let full = self
            .td
            .call(json!({"@type":"getSupergroupFullInfo","supergroup_id":group}))
            .await?;
        if !known && full["description"] != DESCRIPTION {
            return Ok(false);
        }
        let sg = self
            .td
            .call(json!({"@type":"getSupergroup","supergroup_id":group}))
            .await?;
        ensure!(
            full["member_count"] == 1
                && kind(&sg["status"]) == "chatMemberStatusCreator"
                && sg["usernames"]["active_usernames"]
                    .as_array()
                    .is_none_or(Vec::is_empty)
                && sg["has_linked_chat"] != true,
            "PRIVATE"
        );
        Ok(true)
    }
    pub(super) async fn discover(&self, uid: i64) -> Result<Option<i64>> {
        let known = previous(&self.dir, uid, secret(&format!("channel-{uid}"))?)?;
        if let Some(n) = known {
            if let Ok(c) = self.td.call(json!({"@type":"getChat","chat_id":n})).await {
                ensure!(self.verify_channel(&c, true).await?, "PRIVATE");
                return Ok(Some(n));
            }
        }
        // After logout TDLib's local list can be empty, including for private channels.
        // Search alone is not proof of absence. Load both lists to their end (404).
        let mut checked = std::collections::HashSet::new();
        for list in ["chatListMain", "chatListArchive"] {
            loop {
                let page = self
                    .td
                    .call(json!({"@type":"loadChats","chat_list":{"@type":list},"limit":100}))
                    .await;
                let end = match page {
                    Ok(_) => false,
                    Err(e) if e.to_string() == "TD_404" => true,
                    Err(e) => return Err(e),
                };
                if let Some(n) = known {
                    if let Ok(c) = self.td.call(json!({"@type":"getChat","chat_id":n})).await {
                        ensure!(self.verify_channel(&c, true).await?, "PRIVATE");
                        return Ok(Some(n));
                    }
                } else {
                    let chats = self
                        .td
                        .call(json!({"@type":"searchChats","query":"LinkiDrive","limit":100}))
                        .await?;
                    for chat in chats["chat_ids"]
                        .as_array()
                        .ok_or_else(|| anyhow!("CHATS"))?
                    {
                        let n = id(chat)?;
                        if !checked.insert(n) {
                            continue;
                        }
                        let c = self.td.call(json!({"@type":"getChat","chat_id":n})).await?;
                        if self.verify_channel(&c, false).await? {
                            return Ok(Some(n));
                        }
                    }
                }
                if end {
                    break;
                }
            }
        }
        ensure!(known.is_none(), "CHANNEL_UNAVAILABLE");
        Ok(None)
    }
}
#[test]
fn old_installations_reuse_only_their_own_channel() -> Result<()> {
    let root = tempfile::tempdir()?;
    for name in ["vault-12--123", "vault-123--456"] {
        let dir = root.path().join(name);
        std::fs::create_dir(&dir)?;
        std::fs::File::create(dir.join("index.sqlite"))?;
    }
    assert_eq!(previous(root.path(), 12, None)?, Some(-123));
    assert_eq!(previous(root.path(), 123, None)?, Some(-456));
    assert_eq!(previous(root.path(), 1, None)?, None);
    assert_eq!(previous(root.path(), 12, Some("-777".into()))?, Some(-777));
    assert!(previous(root.path(), 12, Some("bad".into())).is_err());
    Ok(())
}
