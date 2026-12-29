//! Local SteamGridDB matches, keyed by the original catalog title.
//! The metadata worker owns this cache. Credentials stay in the vault.
use crate::grid_api::{lookup_allowed, normalized, valid_cover, Metadata};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};

pub(crate) type Cache = HashMap<String, Metadata>;
const FILE: &str = "steamgriddb-cache-v1.json";
const ENTRIES: usize = 256;
// Includes room for JSON escaping of every bounded string.
const MAX_BYTES: usize = 1024 * 1024;

fn text(s: &str, max: usize) -> bool {
    s.len() <= max && !s.trim().is_empty() && !s.chars().any(char::is_control) && !s.contains("://")
}

pub(crate) fn valid(title: &str, data: &Metadata) -> bool {
    lookup_allowed(title)
        && data.id != 0
        && text(&data.name, 512)
        && normalized(title).is_some_and(|term| normalized(&data.name).as_ref() == Some(&term))
        && data.year.is_none_or(|year| (1950..=2099).contains(&year))
        && data.cover.as_deref().is_none_or(valid_cover)
        && data.author.as_deref().is_none_or(|artist| {
            data.cover.is_some() && artist == artist.trim() && text(artist, 128)
        })
}

pub(crate) fn load(root: &Path) -> Cache {
    let Ok(file) = File::open(root.join(FILE)) else {
        return Cache::new();
    };
    let mut bytes = Vec::new();
    if file
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() > MAX_BYTES
    {
        return Cache::new();
    }
    let Ok(mut cache) = serde_json::from_slice::<Cache>(&bytes) else {
        return Cache::new();
    };
    if cache.len() > ENTRIES {
        return Cache::new();
    }
    cache.retain(|title, data| valid(title, data));
    cache
}

pub(crate) fn insert(cache: &mut Cache, title: String, data: Metadata) -> Option<String> {
    if !valid(&title, &data) {
        return None;
    }
    let evicted = if cache.len() >= ENTRIES && !cache.contains_key(&title) {
        // No access history is persisted. Evict one arbitrary existing match.
        let old = cache.keys().next()?.clone();
        cache.remove(&old);
        Some(old)
    } else {
        None
    };
    cache.insert(title, data);
    evicted
}

pub(crate) fn save(root: &Path, cache: &Cache) -> io::Result<()> {
    if cache.len() > ENTRIES || cache.iter().any(|(title, data)| !valid(title, data)) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let bytes = serde_json::to_vec(cache)?;
    if bytes.len() > MAX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    fs::create_dir_all(root)?;
    let path = root.join(FILE);
    let temp = path.with_extension("tmp");
    let write = || -> io::Result<()> {
        let mut file = File::create(&temp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temp, &path)
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(temp);
    })
}

pub(crate) fn clear(root: &Path) -> io::Result<()> {
    let path = root.join(FILE);
    let remove = |file: &Path| match fs::remove_file(file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    };
    remove(&path).and(remove(&path.with_extension("tmp")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(title: &str) -> Metadata {
        Metadata {
            id: 21,
            name: title.into(),
            year: Some(2007),
            verified: true,
            cover: Some("https://cdn2.steamgriddb.com/file/sgdb-cdn/grid/1234567890abcdef1234567890abcdef.png".into()),
            author: Some("Artist".into()),
        }
    }

    #[test]
    fn replacement_preserves_every_other_title_and_only_new_titles_evict() {
        let mut cache = Cache::new();
        for n in 0..ENTRIES {
            assert!(insert(&mut cache, n.to_string(), sample(&n.to_string())).is_none());
        }
        let mut replacement = sample("1");
        replacement.id += 1;
        assert!(insert(&mut cache, "1".into(), replacement.clone()).is_none());
        assert_eq!(cache["1"], replacement);
        assert_eq!(cache.len(), ENTRIES);
        for bad in [" ", "bad\nname", &"é".repeat(257)] {
            assert!(insert(&mut cache, bad.into(), sample(bad)).is_none());
            assert!(!cache.contains_key(bad));
        }
        let old = insert(&mut cache, "New".into(), sample("New")).unwrap();
        assert!(!cache.contains_key(&old));
        assert_eq!(cache.len(), ENTRIES);
        assert!(cache.contains_key("New"));
    }

    #[test]
    fn round_trip_revalidates_modified_records_and_clears_temporary_file() {
        let root = std::env::temp_dir().join(format!("romgi-metadata-{}", std::process::id()));
        let path = root.join(FILE);
        let mut cache = Cache::from([("Meadow (USA)".into(), sample("Meadow®"))]);
        save(&root, &cache).unwrap();
        assert_eq!(load(&root), cache);
        assert!(!path.with_extension("tmp").exists());
        cache.insert("Meadow II".into(), sample("Meadow"));
        cache.insert("roms/Game.zip".into(), sample("roms/Game.zip"));
        let mut unsafe_cover = sample("Untrusted");
        unsafe_cover.cover.as_mut().unwrap().push_str("?token=fake");
        cache.insert("Untrusted".into(), unsafe_cover);
        cache.insert(
            "Bad date".into(),
            Metadata {
                year: Some(1000),
                ..sample("Bad date")
            },
        );
        cache.insert(
            "Bad name".into(),
            Metadata {
                name: "bad\rname".into(),
                ..sample("Bad name")
            },
        );
        assert!(save(&root, &cache).is_err());
        let prior = load(&root);
        assert_eq!(prior.len(), 1);
        fs::write(&path, serde_json::to_vec(&cache).unwrap()).unwrap();
        assert_eq!(load(&root), prior);
        let mut oversized = serde_json::to_vec(&prior).unwrap();
        oversized.resize(MAX_BYTES + 1, b' ');
        fs::write(&path, oversized).unwrap();
        assert!(load(&root).is_empty());
        fs::write(path.with_extension("tmp"), b"partial").unwrap();
        clear(&root).unwrap();
        clear(&root).unwrap();
        assert!(load(&root).is_empty());
        fs::remove_dir(root).unwrap();
    }
}
