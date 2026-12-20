use anyhow::Result;
#[cfg(not(target_os = "android"))]
use keyring::{Entry, Error};
use linkidrive_crypto::Key;
use rusqlite::{params, Connection};
use serde::{de::DeserializeOwned, Serialize};
use std::{path::Path, sync::Mutex};
#[cfg(not(target_os = "android"))]
pub fn secret(name: &str) -> Result<Option<String>> {
    match Entry::new("LinkiApps.LinkiDrive", name)?.get_password() {
        Ok(s) => Ok(Some(s)),
        Err(Error::NoEntry) => Ok(None),
        Err(e) => Err(e.into()),
    }
}
#[cfg(not(target_os = "android"))]
pub fn save_secret(name: &str, data: &str) -> Result<()> {
    Ok(Entry::new("LinkiApps.LinkiDrive", name)?.set_password(data)?)
}
#[cfg(target_os = "android")]
pub use device::*;
#[cfg(any(target_os = "android", test))]
mod device {
    use super::*;
    use rusqlite::OptionalExtension;
    static KEYS: std::sync::OnceLock<Store> = std::sync::OnceLock::new();
    pub fn init_android(dir: &Path, key: Key) -> Result<()> {
        if KEYS.get().is_none() {
            KEYS.set(Store::open(&dir.join("keys.db"), key)?)
                .map_err(|_| anyhow::anyhow!("KEYSTORE"))?;
        }
        Ok(())
    }
    fn keys() -> Result<&'static Store> {
        KEYS.get().ok_or_else(|| anyhow::anyhow!("KEYSTORE"))
    }
    pub fn secret(name: &str) -> Result<Option<String>> {
        let db = keys()?;
        let data: Option<Vec<u8>> = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT v FROM records WHERE bucket='keys' AND k=?",
                [name],
                |r| r.get(0),
            )
            .optional()?;
        data.map(|bytes| {
            Ok(serde_json::from_slice(
                &db.key.open(&format!("ld1/local/keys/{name}"), &bytes)?,
            )?)
        })
        .transpose()
    }
    pub fn save_secret(name: &str, data: &str) -> Result<()> {
        keys()?.save("keys", name, &data)
    }

    #[cfg(test)]
    #[test]
    fn device_keys_are_isolated_and_authenticated() -> Result<()> {
        let root = tempfile::tempdir()?;
        let key = Key::generate();
        init_android(root.path(), Key::parse(&key.export())?)?;
        assert!(secret("a")?.is_none());
        let data = Key::generate().export();
        save_secret("a", &data)?;
        save_secret("b", "second")?;
        assert_eq!(secret("a")?.as_deref(), Some(data.as_str()));
        assert_eq!(secret("b")?.as_deref(), Some("second"));
        let path = root.path().join("keys.db");
        let reopened = Store::open(&path, key)?;
        assert_eq!(reopened.list::<String>("keys")?.len(), 2);
        assert!(Store::open(&path, Key::generate())?
            .list::<String>("keys")
            .is_err());
        reopened
            .conn
            .lock()
            .unwrap()
            .execute("UPDATE records SET k='c' WHERE k='a'", [])?;
        assert!(secret("c").is_err());
        Ok(())
    }
}
pub struct Store {
    conn: Mutex<Connection>,
    key: Key,
}
impl Store {
    pub fn open(path: &Path, key: Key) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
 CREATE TABLE IF NOT EXISTS records(bucket TEXT,k TEXT,v BLOB NOT NULL,PRIMARY KEY(bucket,k));",
        )?;
        Ok(Self {
            conn: Mutex::new(db),
            key,
        })
    }
    pub fn save<T: Serialize>(&self, b: &str, k: &str, v: &T) -> Result<()> {
        let data = self
            .key
            .seal(&format!("ld1/local/{b}/{k}"), &serde_json::to_vec(v)?)?;
        self.conn.lock().unwrap().execute(
            "INSERT OR REPLACE INTO records VALUES (?,?,?)",
            params![b, k, data],
        )?;
        Ok(())
    }
    pub fn remove(&self, b: &str, k: &str) -> Result<()> {
        self.conn
            .lock()
            .unwrap()
            .execute("DELETE FROM records WHERE bucket=? AND k=?", params![b, k])?;
        Ok(())
    }
    pub fn list<T: DeserializeOwned>(&self, b: &str) -> Result<Vec<T>> {
        let db = self.conn.lock().unwrap();
        let mut q = db.prepare("SELECT k,v FROM records WHERE bucket=? ORDER BY rowid")?;
        let mut rows = q.query([b])?;
        let mut result = vec![];
        while let Some(row) = rows.next()? {
            let k: String = row.get(0)?;
            let bytes: Vec<u8> = row.get(1)?;
            result.push(serde_json::from_slice(
                &self.key.open(&format!("ld1/local/{b}/{k}"), &bytes)?,
            )?)
        }
        Ok(result)
    }
}
#[test]
fn encrypted_records() {
    let db = Store::open(Path::new(":memory:"), Key::generate()).unwrap();
    db.save("queue", "1", &"secret name").unwrap();
    assert_eq!(db.list::<String>("queue").unwrap(), ["secret name"]);
    db.conn
        .lock()
        .unwrap()
        .execute("UPDATE records SET k='2'", [])
        .unwrap();
    assert!(db.list::<String>("queue").is_err());
}
