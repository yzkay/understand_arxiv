//! The library as one file, to bring what the browser saved to the Mac app.
//!
//! The file is `MAGIC`, then each entry as its key's length (u32), the key, the length of its
//! bytes (u64) and the bytes, all little-endian. Keys are the cache's, so nothing is converted.

use std::{collections::BTreeMap, io};

use project::Info;

use crate::{Store, StoreError, projects::key};

const MAGIC: &[u8] = b"aRxiv library 1\n";
const INFO: &str = "project.json";

impl Store {
    /// Every saved paper, formula and project, except those in the Trash.
    pub async fn export_library(&self) -> Result<Vec<u8>, StoreError> {
        let mut out = MAGIC.to_vec();
        for key in self.cache.keys("").await? {
            if key.starts_with("trash/") || key.ends_with(".tmp") {
                continue;
            }
            let Some(bytes) = self.cache.get(&key).await? else {
                continue;
            };
            out.extend((key.len() as u32).to_le_bytes());
            out.extend(key.as_bytes());
            out.extend((bytes.len() as u64).to_le_bytes());
            out.extend(bytes);
        }
        Ok(out)
    }

    /// Adds what `file` holds. A paper or formula that is here already is kept. A project is
    /// added if it isn't here, and replaces the one here if it was opened later than that one.
    /// Returns how many projects were added or replaced.
    pub async fn import_library(&self, file: &[u8]) -> Result<usize, StoreError> {
        let entries = entries(file).ok_or_else(not_a_library)?;
        let mut projects: BTreeMap<&str, Vec<(&str, &[u8])>> = BTreeMap::new();
        for (key, bytes) in entries {
            match key
                .strip_prefix("projects/")
                .and_then(|rest| rest.split_once('/'))
            {
                Some((id, _)) => projects.entry(id).or_default().push((key, bytes)),
                None if self.cache.has(key).await => {}
                None => self.cache.put(key, bytes).await?,
            }
        }
        let _lock = self.lock.lock().await;
        let mut added = 0;
        for (id, files) in projects {
            let Some(&(_, info)) = files.iter().find(|(k, _)| *k == key(id, INFO)) else {
                continue; // An unfinished copy.
            };
            let info: Info =
                serde_json::from_slice(info).map_err(|source| StoreError::Project {
                    key: key(id, INFO),
                    source,
                })?;
            if let Ok(here) = self.read_json::<Info>(&key(id, INFO)).await
                && here.last_opened >= info.last_opened
            {
                continue;
            }
            // Written over, not removed first: if a write fails, the old project still opens.
            // `project.json` last: until then a new one is an unfinished copy, not a project.
            let mut files = files;
            files.sort_by_key(|(k, _)| k.ends_with(&format!("/{INFO}")));
            for (k, bytes) in files {
                self.cache.put(k, bytes).await?;
            }
            added += 1;
        }
        Ok(added)
    }
}

fn not_a_library() -> StoreError {
    StoreError::Cache {
        key: "library".into(),
        source: io::Error::new(
            io::ErrorKind::InvalidData,
            "this isn't an aRxiv library file",
        ),
    }
}

/// The entries of a library file, or `None` if it isn't one. Keys that could reach outside the
/// cache folder make the whole file wrong.
fn entries(file: &[u8]) -> Option<Vec<(&str, &[u8])>> {
    let mut rest = file.strip_prefix(MAGIC)?;
    let mut take = |n: usize| {
        let (head, tail) = rest.split_at_checked(n)?;
        rest = tail;
        Some(head)
    };
    let mut entries = Vec::new();
    while let Some(len) = take(4) {
        let key =
            std::str::from_utf8(take(u32::from_le_bytes(len.try_into().ok()?) as usize)?).ok()?;
        let len = u64::from_le_bytes(take(8)?.try_into().ok()?);
        let bytes = take(usize::try_from(len).ok()?)?;
        let safe = key
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..");
        if !safe || key.contains('\\') {
            return None;
        }
        entries.push((key, bytes));
    }
    Some(entries)
}

#[cfg(test)]
mod tests {
    use pollster::block_on;

    use super::*;
    use crate::projects::tests::with_paper;

    #[test]
    fn a_library_brings_papers_and_projects_to_another_store() {
        let (from, meta) = with_paper("library-from");
        let (to, _) = with_paper("library-to");
        block_on(async {
            let id = from.create_project(&meta, "Mine", "", 1).await.unwrap();
            from.trash_project(&from.create_project(&meta, "Gone", "", 2).await.unwrap())
                .await
                .unwrap();
            from.cache.put("math/a.svg", b"<svg/>").await.unwrap();
            let file = from.export_library().await.unwrap();

            assert_eq!(to.import_library(&file).await.unwrap(), 1);
            assert_eq!(to.read_project(&id).await.unwrap().info.name, "Mine");
            assert_eq!(
                to.cache.get("math/a.svg").await.unwrap().unwrap(),
                b"<svg/>"
            );
            assert_eq!(to.projects().await.unwrap().len(), 1);
            // Nothing newer the second time.
            assert_eq!(to.import_library(&file).await.unwrap(), 0);
            assert!(to.import_library(b"not one").await.is_err());
        });
    }

    #[test]
    fn a_project_opened_later_replaces_the_one_here() {
        let (from, meta) = with_paper("library-newer");
        let (to, _) = with_paper("library-older");
        block_on(async {
            let id = from.create_project(&meta, "Old", "", 1).await.unwrap();
            to.import_library(&from.export_library().await.unwrap())
                .await
                .unwrap();
            let mut info = from.read_project(&id).await.unwrap().info;
            info.name = "New".into();
            info.last_opened = 5;
            from.write_json(&key(&id, INFO), &info).await.unwrap();

            assert_eq!(
                to.import_library(&from.export_library().await.unwrap())
                    .await
                    .unwrap(),
                1
            );
            assert_eq!(to.read_project(&id).await.unwrap().info.name, "New");
        });
    }

    #[test]
    fn keys_outside_the_cache_make_the_file_wrong() {
        let mut file = MAGIC.to_vec();
        let key = b"../evil";
        file.extend((key.len() as u32).to_le_bytes());
        file.extend(key);
        file.extend(0u64.to_le_bytes());
        assert!(entries(&file).is_none());
    }
}
