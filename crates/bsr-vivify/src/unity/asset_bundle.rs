use std::collections::HashMap;

use super::{bundle, class, serialized, Error, Value};

pub struct AssetBundle {
    pub bundle: bundle::Bundle,
    pub files: Vec<(String, serialized::SerializedFile)>,
    /// (lower-case container name, file index, path id)
    pub container: Vec<(String, usize, i64)>,
    index: HashMap<(usize, i64), usize>,
    preload: HashMap<ObjRef, u32>,
}

/// (file index in `AssetBundle::files`, path id)
pub type ObjRef = (usize, i64);

/// The `.resource` streams (video / audio data) are read only on demand.
pub fn keep_drawable(n: &bundle::Node) -> bool {
    !n.path.ends_with(".resource")
}

pub fn keep_serialized(n: &bundle::Node) -> bool {
    !n.path.ends_with(".resS") && !n.path.ends_with(".resource")
}

impl AssetBundle {
    pub fn parse(bytes: &[u8]) -> Result<AssetBundle, Error> {
        AssetBundle::parse_nodes(bytes, &|_| true)
    }

    pub fn parse_nodes(
        bytes: &[u8],
        keep: &dyn Fn(&bundle::Node) -> bool,
    ) -> Result<AssetBundle, Error> {
        let bundle = bundle::Bundle::parse_nodes(bytes, keep)?;
        AssetBundle::from_bundle(bundle, keep)
    }

    pub fn parse_player_file(
        name: &str,
        bytes: &[u8],
        types: &AssetBundle,
    ) -> Result<AssetBundle, Error> {
        let mut ab =
            AssetBundle::from_bundle(bundle::Bundle::serialized_file(name, bytes), &|_| true)?;
        for (_, f) in &mut ab.files {
            for (_, t) in &types.files {
                f.borrow_type_trees(t);
            }
        }
        Ok(ab)
    }

    pub fn from_bundle(
        bundle: bundle::Bundle,
        keep: &dyn Fn(&bundle::Node) -> bool,
    ) -> Result<AssetBundle, Error> {
        let mut files = Vec::new();
        for n in &bundle.nodes {
            if !keep_serialized(n) || !keep(n) {
                continue;
            }
            let f = serialized::SerializedFile::parse(bundle.node_data(n))
                .map_err(|e| Error::Format(format!("{}: {e}", n.path)))?;
            files.push((n.path.clone(), f));
        }
        let mut index = HashMap::new();
        for (fi, (_, f)) in files.iter().enumerate() {
            for (oi, o) in f.objects.iter().enumerate() {
                index.insert((fi, o.path_id), oi);
            }
        }
        let mut ab = AssetBundle {
            bundle,
            files,
            container: Vec::new(),
            index,
            preload: HashMap::new(),
        };
        for fi in 0..ab.files.len() {
            let objs: Vec<_> = ab.files[fi]
                .1
                .objects
                .iter()
                .filter(|o| o.class_id == class::ASSET_BUNDLE)
                .cloned()
                .collect();
            for o in objs {
                let v = ab.files[fi].1.read(&o)?;
                for (place, p) in v.array("m_PreloadTable").iter().enumerate() {
                    if let Some(r) = ab.resolve(fi, p) {
                        ab.preload.entry(r).or_insert(place as u32);
                    }
                }
                // vector<pair<string, AssetInfo>>, read as a map
                let Some(Value::Map(pairs)) = v.get("m_Container") else {
                    continue;
                };
                for (k, info) in pairs {
                    let (file_id, path_id) = info.get("asset").map_or((0, 0), |a| a.pptr());
                    if let Some(t) = ab.resolve_file(fi, file_id) {
                        ab.container
                            .push((k.as_str().unwrap_or("").to_string(), t, path_id));
                    }
                }
            }
        }
        Ok(ab)
    }

    /// PPtr m_FileID: 0 = the file itself, n = externals[n-1].
    pub fn resolve_file(&self, from: usize, file_id: i64) -> Option<usize> {
        if file_id == 0 {
            return Some(from);
        }
        let ext = self.files[from].1.externals.get(file_id as usize - 1)?;
        let name = ext
            .path
            .rsplit('/')
            .next()
            .unwrap_or(&ext.path)
            .to_ascii_lowercase();
        self.files
            .iter()
            .position(|(p, _)| p.to_ascii_lowercase() == name)
    }

    pub fn resolve(&self, from: usize, pptr: &Value) -> Option<ObjRef> {
        let (file_id, path_id) = pptr.pptr();
        if path_id == 0 {
            return None;
        }
        Some((self.resolve_file(from, file_id)?, path_id))
    }

    /// Unity hands out instance IDs in this order: the preload table's PPtrs first, the rest later.
    pub fn load_order(&self, r: ObjRef) -> u32 {
        self.preload.get(&r).copied().unwrap_or(u32::MAX)
    }

    pub fn info(&self, r: ObjRef) -> Option<&serialized::ObjectInfo> {
        let oi = *self.index.get(&r)?;
        Some(&self.files[r.0].1.objects[oi])
    }

    pub fn class_of(&self, r: ObjRef) -> i32 {
        self.info(r).map(|o| o.class_id).unwrap_or(-1)
    }

    pub fn read(&self, r: ObjRef) -> Result<Value, Error> {
        let o = self
            .info(r)
            .ok_or_else(|| Error::Format(format!("no object {r:?}")))?;
        self.files[r.0].1.read(o)
    }

    pub fn find(&self, name: &str) -> Option<ObjRef> {
        let lname = name.to_ascii_lowercase();
        self.container
            .iter()
            .find(|(n, _, _)| *n == lname)
            .map(|(_, f, p)| (*f, *p))
    }

    pub fn objects(&self) -> impl Iterator<Item = (usize, &serialized::ObjectInfo)> {
        self.files
            .iter()
            .enumerate()
            .flat_map(|(fi, (_, f))| f.objects.iter().map(move |o| (fi, o)))
    }

    pub fn stream(&self, si: &Value) -> Option<&[u8]> {
        let path = si.string("path");
        if path.is_empty() {
            return None;
        }
        let off = si.int("offset").max(0) as usize;
        let size = si.int("size").max(0) as usize;
        self.bundle.resource(path)?.get(off..off + size)
    }

    pub(crate) fn builtin(&self, from: usize, pptr: &Value) -> Option<i64> {
        let (file_id, path_id) = pptr.pptr();
        let ext = self
            .files
            .get(from)?
            .1
            .externals
            .get((file_id - 1).max(0) as usize)?;
        (file_id > 0
            && ext
                .path
                .to_ascii_lowercase()
                .contains("unity default resources"))
        .then_some(path_id)
    }
}
