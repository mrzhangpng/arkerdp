use crate::model::{AppSettings, ConnectionGroup, ConnectionProfile, unix_now};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

static ID_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON parse/serialize error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct ConnectionsFile {
    #[serde(default = "default_schema_version")]
    schema_version: u32,
    #[serde(default)]
    groups: Vec<ConnectionGroup>,
    #[serde(default)]
    profiles: Vec<ConnectionProfile>,
}

const fn default_schema_version() -> u32 {
    1
}

/// Manages unlimited connection profiles, groups, and app preferences on disk.
#[derive(Clone, Debug)]
pub struct AppStore {
    data_dir: PathBuf,
    pub groups: Vec<ConnectionGroup>,
    pub profiles: Vec<ConnectionProfile>,
    pub settings: AppSettings,
}

impl AppStore {
    pub fn default_data_dir() -> PathBuf {
        if let Ok(local) = std::env::var("LOCALAPPDATA")
            && !local.trim().is_empty()
        {
            return PathBuf::from(local).join("ArkeRDP");
        }
        PathBuf::from(".arkerdp")
    }

    pub fn load_default() -> Result<Self, StoreError> {
        Self::load_from_dir(Self::default_data_dir())
    }

    pub fn load_from_dir(data_dir: PathBuf) -> Result<Self, StoreError> {
        fs::create_dir_all(&data_dir)?;
        let conn_path = data_dir.join("connections.json");
        let settings_path = data_dir.join("settings.json");

        let (groups, profiles) = if conn_path.exists() {
            let text = fs::read_to_string(&conn_path)?;
            let parsed: ConnectionsFile = serde_json::from_str(&text).unwrap_or_default();
            (parsed.groups, parsed.profiles)
        } else {
            let default_groups = vec![
                ConnectionGroup {
                    id: "grp-prod".to_owned(),
                    name: "生产环境".to_owned(),
                    color_hex: Some(0xc2410c),
                    order: 0,
                },
                ConnectionGroup {
                    id: "grp-test".to_owned(),
                    name: "测试 / 预发".to_owned(),
                    color_hex: Some(0x0078d4),
                    order: 1,
                },
                ConnectionGroup {
                    id: "grp-office".to_owned(),
                    name: "办公与跳板机".to_owned(),
                    color_hex: Some(0x2e8b3a),
                    order: 2,
                },
            ];
            (default_groups, Vec::new())
        };

        let settings = if settings_path.exists() {
            let text = fs::read_to_string(&settings_path)?;
            serde_json::from_str(&text).unwrap_or_default()
        } else {
            AppSettings::default()
        };

        Ok(Self {
            data_dir,
            groups,
            profiles,
            settings,
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn save_connections(&self) -> Result<(), StoreError> {
        fs::create_dir_all(&self.data_dir)?;
        let payload = ConnectionsFile {
            schema_version: 1,
            groups: self.groups.clone(),
            profiles: self.profiles.clone(),
        };
        atomic_write(
            &self.data_dir.join("connections.json"),
            &serde_json::to_vec_pretty(&payload)?,
        )?;
        Ok(())
    }

    pub fn save_settings(&self) -> Result<(), StoreError> {
        fs::create_dir_all(&self.data_dir)?;
        atomic_write(
            &self.data_dir.join("settings.json"),
            &serde_json::to_vec_pretty(&self.settings)?,
        )?;
        Ok(())
    }

    pub fn next_id(prefix: &str) -> String {
        let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}-{}-{seq}", unix_now())
    }

    pub fn upsert_profile(&mut self, mut profile: ConnectionProfile) {
        profile.updated_at_unix = unix_now();
        if let Some(existing) = self.profiles.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile;
        } else {
            self.profiles.push(profile);
        }
    }

    pub fn remove_profile(&mut self, id: &str) -> Option<ConnectionProfile> {
        let idx = self.profiles.iter().position(|p| p.id == id)?;
        Some(self.profiles.remove(idx))
    }

    pub fn mark_connected(&mut self, id: &str) {
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == id) {
            p.use_count = p.use_count.saturating_add(1);
            p.last_connected_unix = Some(unix_now());
        }
    }

    /// Merges discovered profiles (e.g. Windows Registry MRU or `.rdp` files) without duplicating same host+port+user.
    /// Returns the number of newly added profiles.
    pub fn merge_imported(&mut self, incoming: Vec<ConnectionProfile>) -> usize {
        let mut added = 0;
        for item in incoming {
            let exists = self.profiles.iter().any(|p| {
                p.host.eq_ignore_ascii_case(item.host.trim())
                    && p.port == item.port
                    && (item.username.is_empty()
                        || p.username.eq_ignore_ascii_case(item.username.trim()))
            });
            if !exists {
                self.profiles.push(item);
                added += 1;
            }
        }
        added
    }

    /// Deduplicates profiles sharing the same `(host, port, username)` (case-insensitive),
    /// keeping the richest profile (saved password / favorite / grouped / most used) and merging
    /// tags, notes, and favorite state. Returns `(removed_count, removed_ids)`.
    pub fn deduplicate_profiles(&mut self) -> (usize, Vec<String>) {
        use std::collections::HashMap;

        fn quality_score(p: &ConnectionProfile) -> (u8, u8, u8, u64, u64) {
            (
                u8::from(p.has_saved_password),
                u8::from(p.favorite),
                u8::from(p.group_id.is_some()),
                p.use_count,
                p.last_connected_unix.unwrap_or(0),
            )
        }

        let mut kept: Vec<ConnectionProfile> = Vec::with_capacity(self.profiles.len());
        let mut index_by_key: HashMap<(String, u16, String), usize> = HashMap::new();
        let mut removed_ids = Vec::new();

        for item in self.profiles.drain(..) {
            let key = (
                item.host.trim().to_ascii_lowercase(),
                item.port,
                item.username.trim().to_ascii_lowercase(),
            );
            if let Some(&idx) = index_by_key.get(&key) {
                let existing = &mut kept[idx];
                if quality_score(&item) > quality_score(existing) {
                    let mut winner = item;
                    let loser = std::mem::replace(existing, winner.clone());
                    merge_metadata(&mut winner, &loser);
                    *existing = winner;
                    removed_ids.push(loser.id);
                } else {
                    merge_metadata(existing, &item);
                    removed_ids.push(item.id);
                }
            } else {
                index_by_key.insert(key, kept.len());
                kept.push(item);
            }
        }

        self.profiles = kept;
        let removed_count = removed_ids.len();
        (removed_count, removed_ids)
    }

    pub fn all_tags(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        for p in &self.profiles {
            for t in &p.tags {
                let trimmed = t.trim();
                if !trimmed.is_empty() {
                    set.insert(trimmed.to_owned());
                }
            }
        }
        set.into_iter().collect()
    }
}

fn merge_metadata(dst: &mut ConnectionProfile, src: &ConnectionProfile) {
    dst.favorite |= src.favorite;
    if dst.group_id.is_none() {
        dst.group_id = src.group_id.clone();
    }
    if dst.domain.trim().is_empty() && !src.domain.trim().is_empty() {
        dst.domain = src.domain.clone();
    }
    if dst.notes.trim().is_empty() && !src.notes.trim().is_empty() {
        dst.notes = src.notes.clone();
    }
    for tag in &src.tags {
        if !dst.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            dst.tags.push(tag.clone());
        }
    }
    dst.use_count = dst.use_count.saturating_add(src.use_count);
    dst.last_connected_unix = match (dst.last_connected_unix, src.last_connected_unix) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
}

fn atomic_write(path: &Path, data: &[u8]) -> Result<(), std::io::Error> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, data)?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlimited_profiles_and_dedup_merge() {
        let dir = std::env::temp_dir().join(format!("arkerdp-test-{}", unix_now()));
        let mut store = AppStore::load_from_dir(dir.clone()).unwrap();
        let batch: Vec<ConnectionProfile> = (0..25)
            .map(|i| ConnectionProfile::new(format!("id-{i}"), format!("Srv-{i}"), format!("10.0.0.{i}")))
            .collect();
        let added = store.merge_imported(batch);
        assert_eq!(added, 25);
        assert_eq!(store.profiles.len(), 25);
        store.save_connections().unwrap();

        let reloaded = AppStore::load_from_dir(dir.clone()).unwrap();
        assert_eq!(reloaded.profiles.len(), 25);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn deduplicate_keeps_richest_and_merges_tags() {
        let dir = std::env::temp_dir().join(format!("arkerdp-dedup-{}", unix_now()));
        let mut store = AppStore::load_from_dir(dir.clone()).unwrap();

        let mut p1 = ConnectionProfile::new("id-1", "Dup1", "10.1.1.1");
        p1.username = "Admin".into();
        p1.tags.push("MRU".into());

        let mut p2 = ConnectionProfile::new("id-2", "Prod Box", "10.1.1.1");
        p2.username = "admin".into();
        p2.has_saved_password = true;
        p2.favorite = true;
        p2.tags.push("生产".into());

        store.profiles = vec![p1, p2];
        let (removed, ids) = store.deduplicate_profiles();
        assert_eq!(removed, 1);
        assert_eq!(ids, vec!["id-1".to_owned()]);
        assert_eq!(store.profiles.len(), 1);
        assert_eq!(store.profiles[0].id, "id-2");
        assert!(store.profiles[0].tags.iter().any(|t| t == "MRU"));
        assert!(store.profiles[0].tags.iter().any(|t| t == "生产"));
        let _ = fs::remove_dir_all(dir);
    }
}
