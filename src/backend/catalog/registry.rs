//! Each address has a stable slot for favorites and a replaceable on-disk copy.
//! Commit a new index only after the new database opens. Never follow a catalog's
//! idea of where its cache belongs or delete a source selected by the user.
use super::*;

const INDEX: &str = "catalogs.json";

// The catalog worker stages imports as incoming-<pid>-<slot>. A process
// killed while building the SQLite indexes can leave both a database and
// a journal here. Keep this process's work, installed copies and user files.
fn clean_interrupted_imports(root: &Path) {
    let dir = root.join("catalogs");
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(files) = fs::read_dir(dir) else { return };
    for entry in files.flatten() {
        let name = entry.file_name();
        let Some(stem) = name.to_str().and_then(|n| n.strip_prefix("incoming-")) else {
            continue;
        };
        let base = stem.strip_suffix("-journal").unwrap_or(stem);
        let Some((pid, id)) = base.split_once('-') else {
            continue;
        };
        let (Ok(pid), Ok(id)) = (pid.parse::<u32>(), id.parse::<u64>()) else {
            continue;
        };
        if pid != std::process::id()
            && base == format!("{pid}-{id}")
            && entry.file_type().is_ok_and(|t| t.is_file())
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Record {
    source: String,
    slot: u64,
    file: Option<u64>,
    #[serde(default)]
    version: String,
}

impl Record {
    fn path(&self, root: &Path) -> PathBuf {
        match self.file {
            Some(id) => root.join("catalogs").join(format!("{id}.db")),
            None => root.join("catalog.db"), // pre-multi-catalog layout
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Registry {
    next: u64,
    active: u64,
    records: Vec<Record>,
}

impl Registry {
    fn load(root: &Path) -> Result<Self, String> {
        let path = root.join(INDEX);
        if !path.exists() {
            let legacy = root.join("catalog.db");
            if !legacy.is_file() {
                return Ok(Self::default());
            }
            let source = fs::read_to_string(root.join("source.txt")).unwrap_or_default();
            let source = if source.trim().is_empty() {
                legacy.display().to_string()
            } else if source.trim()
                == "https://raw.githubusercontent.com/caprado/romgi/main/db/romdb.db.gz"
            {
                // Same archive. The next explicit refresh can now check metadata.
                crate::model::DEFAULT_CATALOG.to_owned()
            } else {
                source.trim().to_owned()
            };
            // Keep this database in place, even when upgrading without network.
            return Ok(Self {
                next: 1,
                active: 0,
                records: vec![Record {
                    slot: 0,
                    source,
                    file: None,
                    version: String::new(),
                }],
            });
        }
        let file = File::open(path).map_err(|_| "Can't read the catalog list.")?;
        let index: Self = serde_json::from_reader(file.take(8 * 1024 * 1024))
            .map_err(|_| "Can't read the saved catalog list.")?;
        let mut slots = std::collections::HashSet::new();
        let mut sources = std::collections::HashSet::new();
        let mut files = std::collections::HashSet::new();
        for r in &index.records {
            if !slots.insert(r.slot)
                || !sources.insert(&r.source)
                || !files.insert(r.file)
                || r.slot >= index.next
                || r.file.is_some_and(|id| id >= index.next)
                || (r.file.is_none() && r.slot != 0)
                || r.source.is_empty()
                || r.source.len() > 8192
            {
                return Err("Invalid saved catalog list.".into());
            }
        }
        if !slots.contains(&index.active) {
            return Err("No active catalog in the saved list.".into());
        }
        Ok(index)
    }

    fn save(&self, root: &Path) -> Result<(), String> {
        let data = serde_json::to_vec(self).map_err(|_| "Can't encode catalog list.")?;
        if data.len() > 8 * 1024 * 1024 {
            return Err("Catalog list is full.".into());
        }
        save(&root.join(INDEX), &data).map_err(|_| "Can't save catalog list.".into())
    }

    fn open(&self, root: &Path, record: &Record) -> Result<(Catalog, Metadata), String> {
        let (db, mut meta) =
            Catalog::open(&record.path(root), record.source.clone()).map_err(|_| INVALID)?;
        meta.version = record.version.clone();
        Ok(self.tag(db, meta, record.slot))
    }

    fn tag(&self, mut db: Catalog, mut meta: Metadata, slot: u64) -> (Catalog, Metadata) {
        db.slot = slot;
        meta.slot = slot;
        meta.catalogs = self.records.iter().map(|r| r.source.clone()).collect();
        (db, meta)
    }

    pub(super) fn initial(root: &Path) -> Result<(Catalog, Metadata), String> {
        clean_interrupted_imports(root);
        let mut index = Self::load(root)?;
        if index.records.is_empty() {
            return Err("Import a catalog to start browsing.".into());
        }
        let active = index.active;
        // A missing active file should not lock out other cached catalogs.
        for r in index
            .records
            .iter()
            .filter(|r| r.slot == active)
            .chain(index.records.iter().filter(|r| r.slot != active))
        {
            if let Ok(result) = index.open(root, r) {
                index.active = r.slot;
                if !root.join(INDEX).exists() || index.active != active {
                    index.save(root)?;
                }
                return Ok(result);
            }
        }
        Err(INVALID.into())
    }

    pub(super) fn change(
        root: &Path,
        source: String,
        remove: bool,
    ) -> Result<(Catalog, Metadata), String> {
        let mut index = Self::load(root)?;
        let position = index
            .records
            .iter()
            .position(|r| r.source == source)
            .ok_or("That catalog isn't saved on this device.")?;
        let selected = &index.records[position];
        if remove {
            if selected.slot == index.active {
                return Err("Switch catalogs before removing this one.".into());
            }
            let stale = index.records.remove(position);
            let current = index
                .records
                .iter()
                .find(|r| r.slot == index.active)
                .ok_or("No active catalog.")?;
            let result = index.open(root, current)?;
            index.save(root)?;
            let _ = fs::remove_file(stale.path(root));
            return Ok(result);
        }
        let result = index.open(root, selected)?;
        index.active = selected.slot;
        index.save(root)?;
        Ok(result)
    }

    pub(super) fn import(
        root: &Path,
        source: String,
        tx: &Sender<Notice>,
    ) -> Result<(Catalog, Metadata), String> {
        if source.is_empty() || source.len() > 8192 || source.chars().any(char::is_control) {
            return Err("Enter a valid catalog address.".into());
        }
        let mut index = Self::load(root)?;
        let dir = root.join("catalogs");
        fs::create_dir_all(&dir).map_err(|_| "Can't create the catalog folder.")?;
        let id = loop {
            let id = index.next;
            index.next = id.checked_add(1).ok_or("Catalog list is full.")?;
            if !dir.join(format!("{id}.db")).exists()
                && !dir
                    .join(format!("incoming-{}-{id}", std::process::id()))
                    .exists()
            {
                break id;
            }
        };
        let existing = index.records.iter().position(|r| r.source == source);
        let slot = existing.map_or(id, |i| index.records[i].slot);
        let mut record = Record {
            slot,
            source: source.clone(),
            file: Some(id),
            version: String::new(),
        };
        let path = record.path(root);
        let tmp = dir.join(format!("incoming-{}-{id}", std::process::id()));
        if tmp.exists() {
            return Err("Catalog staging file is already in use.".into());
        }
        let imported = install(&tmp, &path, &source, tx);
        if imported.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        let (db, meta) = imported?;
        record.version = meta.version.clone();
        let stale = if let Some(i) = existing {
            Some(std::mem::replace(&mut index.records[i], record))
        } else {
            index.records.push(record);
            None
        };
        index.active = slot;
        if let Err(e) = index.save(root) {
            drop(db);
            let _ = fs::remove_file(path);
            return Err(e);
        }
        if let Some(old) = stale {
            let _ = fs::remove_file(old.path(root));
        }
        Ok(index.tag(db, meta, slot))
    }
}
