use anyhow::Result;
use keyring::{Entry, Error};
use linkidrive_crypto::Key;
use rusqlite::{params, Connection};
use serde::{de::DeserializeOwned, Serialize};
use std::{path::Path, sync::Mutex};
pub fn secret(name: &str) -> Result<Option<String>> {
    match Entry::new("LinkiApps.LinkiDrive", name)?.get_password() {
        Ok(s) => Ok(Some(s)),
        Err(Error::NoEntry) => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub fn save_secret(name: &str, data: &str) -> Result<()> {
    Ok(Entry::new("LinkiApps.LinkiDrive", name)?.set_password(data)?)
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
