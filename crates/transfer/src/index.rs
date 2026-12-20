use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Item {
    pub id: String,
    pub parent: String,
    pub name: String,
    pub folder: bool,
    pub favorite: bool,
    pub size: u64,
    pub date: i64,
    pub chunk: u64,
    pub parts: Vec<i64>,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub enum Event {
    Init,
    Put(Item),
    Rename(String, String),
    Move(Vec<String>, String),
    Star(Vec<String>, bool),
    Delete(Vec<String>),
}
pub fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 255
        && !name.ends_with(['.', ' '])
        && !name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
        && !matches!(
            name.split('.')
                .next()
                .unwrap_or("")
                .trim()
                .to_uppercase()
                .as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
}
#[derive(Default)]
pub struct Index {
    pub log: BTreeMap<i64, Event>,
    pub items: HashMap<String, Item>,
    pub ready: bool,
}
impl Index {
    pub fn parent_ok(&self, parent: &str, ids: &[String]) -> bool {
        let mut p = parent;
        while !p.is_empty() {
            if ids.iter().any(|id| id == p) {
                return false;
            }
            let Some(item) = self.items.get(p) else {
                return false;
            };
            if !item.folder {
                return false;
            }
            p = &item.parent;
        }
        true
    }
    pub fn validate(&self, e: &Event) -> Result<()> {
        match e {
            Event::Init => ensure!(!self.ready, "EXISTS"),
            Event::Put(i) => {
                ensure!(valid_name(&i.name), "NAME");
                ensure!(self.parent_ok(&i.parent, &[]), "PARENT")
            }
            Event::Rename(id, n) => ensure!(self.items.contains_key(id) && valid_name(n), "NAME"),
            Event::Move(ids, p) => ensure!(self.parent_ok(p, ids), "PARENT"),
            _ => (),
        }
        Ok(())
    }
    pub fn rebuild(&mut self) {
        self.ready = false;
        self.items.clear();
        let log = std::mem::take(&mut self.log);
        for event in log.values() {
            self.apply(event)
        }
        self.log = log;
    }
    pub fn insert(&mut self, id: i64, e: Event) {
        if self.log.contains_key(&id) {
            return;
        }
        let tail = self.log.keys().next_back().is_none_or(|last| id > *last);
        if tail {
            self.apply(&e)
        }
        self.log.insert(id, e);
        if !tail {
            self.rebuild()
        }
    }
    fn apply(&mut self, e: &Event) {
        match e {
            Event::Init => self.ready = true,
            Event::Put(i)
                if valid_name(&i.name) && !i.id.is_empty() && !self.items.contains_key(&i.id) =>
            {
                let mut i = i.clone();
                if !self.parent_ok(&i.parent, &[]) {
                    i.parent.clear()
                }
                self.items.insert(i.id.clone(), i);
            }
            Event::Rename(id, name) if valid_name(name) => {
                if let Some(i) = self.items.get_mut(id) {
                    i.name = name.clone()
                }
            }
            Event::Move(ids, p) if self.parent_ok(p, ids) => {
                for id in ids {
                    if let Some(i) = self.items.get_mut(id) {
                        i.parent = p.clone()
                    }
                }
            }
            Event::Star(ids, on) => {
                for id in ids {
                    if let Some(i) = self.items.get_mut(id) {
                        i.favorite = *on
                    }
                }
            }
            Event::Delete(ids) => {
                let removed: HashSet<_> = ids.iter().collect();
                self.items.retain(|id, _| !removed.contains(id));
                for i in self.items.values_mut() {
                    if removed.contains(&i.parent) {
                        i.parent.clear()
                    }
                }
            }
            _ => (),
        }
    }
    pub fn descendants(&self, ids: Vec<String>) -> Vec<String> {
        let mut ids: HashSet<_> = ids.into_iter().collect();
        loop {
            let n = ids.len();
            for i in self.items.values() {
                if ids.contains(&i.parent) {
                    ids.insert(i.id.clone());
                }
            }
            if n == ids.len() {
                break;
            }
        }
        ids.into_iter().collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn folder(id: &str, p: &str) -> Event {
        Event::Put(Item {
            id: id.into(),
            parent: p.into(),
            name: id.into(),
            folder: true,
            size: 0,
            chunk: 0,
            date: 0,
            favorite: false,
            parts: vec![],
        })
    }
    #[test]
    fn out_of_order_cycle_and_delete() {
        let mut i = Index::default();
        i.insert(2, folder("b", "a"));
        i.insert(1, folder("a", ""));
        i.insert(3, Event::Move(vec!["a".into()], "b".into()));
        assert_eq!(i.items["a"].parent, "");
        assert_eq!(i.items["b"].parent, "a");
        i.insert(5, Event::Rename("b".into(), "new".into()));
        i.insert(4, Event::Rename("b".into(), "old".into()));
        assert_eq!(i.items["b"].name, "new");
        assert_eq!(i.descendants(vec!["a".into()]).len(), 2);
        i.insert(6, Event::Delete(vec!["a".into()]));
        assert_eq!(i.items["b"].parent, "")
    }
    #[test]
    fn reject_paths() {
        for n in ["..", "x/y", "C:evil", "NUL.txt", "x\\y", "a."] {
            assert!(!valid_name(n))
        }
    }
}
