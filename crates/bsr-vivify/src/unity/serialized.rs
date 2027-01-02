//! Player bundles keep their type trees: every object reads generically into a [`Value`] tree.

use std::collections::HashMap;

use crate::unity::reader::Reader;
use crate::unity::value::Value;
use crate::Error;

type Hash = [u8; 16];

#[derive(Debug, Clone)]
pub struct TypeNode {
    pub version: u16,
    pub level: u8,
    pub type_flags: u8,
    pub type_name: String,
    pub name: String,
    pub byte_size: i32,
    pub index: i32,
    pub meta_flag: i32,
}

#[derive(Debug, Clone, Default)]
pub struct SerializedType {
    pub class_id: i32,
    pub stripped: bool,
    pub script_type_index: i16,
    pub hash: [u8; 16],
    pub nodes: Vec<TypeNode>,
    pub end: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct ObjectInfo {
    pub path_id: i64,
    pub byte_start: u64,
    pub byte_size: u32,
    pub type_index: i32,
    pub class_id: i32,
}

#[derive(Debug, Clone)]
pub struct External {
    pub path: String,
}

pub struct SerializedFile {
    pub version: u32,
    pub unity_version: String,
    pub target_platform: i32,
    pub big_endian: bool,
    pub type_tree: bool,
    pub types: Vec<SerializedType>,
    pub objects: Vec<ObjectInfo>,
    pub externals: Vec<External>,
    pub data: Vec<u8>,
}

/// Unity's built-in type-tree strings (offsets with the 0x80000000 bit), in offset order.
const COMMON_STRINGS: &[&str] = &[
    "AABB",
    "AnimationClip",
    "AnimationCurve",
    "AnimationState",
    "Array",
    "Base",
    "BitField",
    "bitset",
    "bool",
    "char",
    "ColorRGBA",
    "Component",
    "data",
    "deque",
    "double",
    "dynamic_array",
    "FastPropertyName",
    "first",
    "float",
    "Font",
    "GameObject",
    "Generic Mono",
    "GradientNEW",
    "GUID",
    "GUIStyle",
    "int",
    "list",
    "long long",
    "map",
    "Matrix4x4f",
    "MdFour",
    "MonoBehaviour",
    "MonoScript",
    "m_ByteSize",
    "m_Curve",
    "m_EditorClassIdentifier",
    "m_EditorHideFlags",
    "m_Enabled",
    "m_ExtensionPtr",
    "m_GameObject",
    "m_Index",
    "m_IsArray",
    "m_IsStatic",
    "m_MetaFlag",
    "m_Name",
    "m_ObjectHideFlags",
    "m_PrefabInternal",
    "m_PrefabParentObject",
    "m_Script",
    "m_StaticEditorFlags",
    "m_Type",
    "m_Version",
    "Object",
    "pair",
    "PPtr<Component>",
    "PPtr<GameObject>",
    "PPtr<Material>",
    "PPtr<MonoBehaviour>",
    "PPtr<MonoScript>",
    "PPtr<Object>",
    "PPtr<Prefab>",
    "PPtr<Sprite>",
    "PPtr<TextAsset>",
    "PPtr<Texture>",
    "PPtr<Texture2D>",
    "PPtr<Transform>",
    "Prefab",
    "Quaternionf",
    "Rectf",
    "RectInt",
    "RectOffset",
    "second",
    "set",
    "short",
    "size",
    "SInt16",
    "SInt32",
    "SInt64",
    "SInt8",
    "staticvector",
    "string",
    "TextAsset",
    "TextMesh",
    "Texture",
    "Texture2D",
    "Transform",
    "TypelessData",
    "UInt16",
    "UInt32",
    "UInt64",
    "UInt8",
    "unsigned int",
    "unsigned long long",
    "unsigned short",
    "vector",
    "Vector2f",
    "Vector3f",
    "Vector4f",
    "m_ScriptingClassIdentifier",
    "Gradient",
    "Type*",
    "int2_storage",
    "int3_storage",
    "BoundsInt",
    "m_CorrespondingSourceObject",
    "m_PrefabInstance",
    "m_PrefabAsset",
    "FileSize",
    "Hash128",
    "RenderingLayerMask",
    "fixed_array",
    "EntityId",
];

fn common_string(offset: u32) -> String {
    let mut pos = 0u32;
    for s in COMMON_STRINGS {
        if pos == offset {
            return (*s).to_string();
        }
        pos += s.len() as u32 + 1;
    }
    offset.to_string()
}

fn buffer_string(buf: &[u8], v: u32) -> String {
    if v & 0x8000_0000 != 0 {
        return common_string(v & 0x7fff_ffff);
    }
    let s = v as usize;
    if s >= buf.len() {
        return String::new();
    }
    let len = buf[s..]
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(buf.len() - s);
    String::from_utf8_lossy(&buf[s..s + len]).into_owned()
}

fn subtree_ends(nodes: &[TypeNode]) -> Vec<usize> {
    let mut end = vec![nodes.len(); nodes.len()];
    for i in 0..nodes.len() {
        let l = nodes[i].level;
        for j in i + 1..nodes.len() {
            if nodes[j].level <= l {
                end[i] = j;
                break;
            }
        }
    }
    end
}

impl SerializedFile {
    pub fn parse(bytes: &[u8]) -> Result<SerializedFile, Error> {
        let mut r = Reader::new(bytes, true);
        // metadata size, file size
        r.skip(8)?;
        let version = r.u32()?;
        let mut data_offset = r.u32()? as u64;
        if version < 9 {
            return Err(Error::Format(format!(
                "serialized file version {version} too old"
            )));
        }
        let endian = r.u8()?;
        r.skip(3)?;
        if version >= 22 {
            // metadata size (u32), file size (i64)
            r.skip(12)?;
            data_offset = r.i64()? as u64;
            r.skip(8)?;
        }
        r.big_endian = endian != 0;
        let unity_version = r.cstr()?;
        let target_platform = r.i32()?;
        let type_tree = if version >= 13 { r.bool()? } else { true };

        let type_count = r.i32()?;
        let mut types = Vec::with_capacity(type_count.max(0) as usize);
        let mut trees = Vec::with_capacity(types.capacity());
        for _ in 0..type_count {
            let (t, tree) = read_type(&mut r, version, type_tree, false)?;
            types.push(t);
            trees.push(tree);
        }
        let mut big_id = 0;
        if (7..14).contains(&version) {
            big_id = r.i32()?;
        }
        let object_count = r.i32()?;
        let mut objects = Vec::with_capacity(object_count.max(0) as usize);
        for _ in 0..object_count {
            let path_id = if big_id != 0 {
                r.i64()?
            } else if version < 14 {
                r.i32()? as i64
            } else {
                r.align(4);
                r.i64()?
            };
            let byte_start = if version >= 22 {
                r.i64()? as u64
            } else {
                r.u32()? as u64
            } + data_offset;
            let byte_size = r.u32()?;
            let type_index = r.i32()?;
            let class_id = if version < 16 {
                r.u16()? as i32
            } else {
                types
                    .get(type_index as usize)
                    .map(|t| t.class_id)
                    .unwrap_or(-1)
            };
            if version < 11 {
                r.u16()?;
            }
            if (11..17).contains(&version) {
                r.i16()?;
            }
            if version == 15 || version == 16 {
                r.u8()?;
            }
            objects.push(ObjectInfo {
                path_id,
                byte_start,
                byte_size,
                type_index,
                class_id,
            });
        }
        if version >= 11 {
            let script_count = r.i32()?;
            for _ in 0..script_count {
                r.i32()?;
                if version < 14 {
                    r.i32()?;
                } else {
                    r.align(4);
                    r.i64()?;
                }
            }
        }
        let ext_count = r.i32()?;
        let mut externals = Vec::new();
        for _ in 0..ext_count {
            // temp path, GUID, type
            r.cstr()?;
            r.skip(20)?;
            externals.push(External { path: r.cstr()? });
        }
        if version >= 20 {
            let ref_count = r.i32()?;
            for _ in 0..ref_count {
                read_type(&mut r, version, type_tree, true)?;
            }
        }
        let mut shared = HashMap::new();
        if version >= 26 {
            let count = r.i32()?;
            for _ in 0..count {
                let (hash, tree) = read_hashed_tree(&mut r)?;
                shared.insert(hash, tree);
            }
        }
        for (t, tree) in types.iter_mut().zip(&trees) {
            tree.expand(&shared, 0, &mut t.nodes)?;
            t.end = subtree_ends(&t.nodes);
        }
        Ok(SerializedFile {
            version,
            unity_version,
            target_platform,
            big_endian: endian != 0,
            type_tree,
            types,
            objects,
            externals,
            data: bytes.to_vec(),
        })
    }

    /// Unity writes player data files (unity_builtin_extra, *.assets) without type trees
    pub fn borrow_type_trees(&mut self, from: &SerializedFile) -> usize {
        let mut n = 0;
        for t in self.types.iter_mut().filter(|t| t.nodes.is_empty()) {
            if let Some(s) = from
                .types
                .iter()
                .find(|s| s.class_id == t.class_id && s.hash == t.hash && !s.nodes.is_empty())
            {
                t.nodes = s.nodes.clone();
                t.end = s.end.clone();
                n += 1;
            }
        }
        n
    }

    pub fn object(&self, path_id: i64) -> Option<&ObjectInfo> {
        self.objects.iter().find(|o| o.path_id == path_id)
    }

    pub fn object_bytes(&self, o: &ObjectInfo) -> &[u8] {
        let s = o.byte_start as usize;
        let e = (s + o.byte_size as usize).min(self.data.len());
        &self.data[s.min(e)..e]
    }

    pub fn read(&self, o: &ObjectInfo) -> Result<Value, Error> {
        let t = self
            .types
            .get(o.type_index as usize)
            .ok_or_else(|| Error::Format(format!("object {} has no type", o.path_id)))?;
        if t.nodes.is_empty() {
            return Err(Error::Format(format!(
                "class {} has no type tree",
                t.class_id
            )));
        }
        let bytes = self.object_bytes(o);
        let mut r = Reader::new(bytes, self.big_endian);
        let mut fields = Vec::new();
        let mut i = 1;
        while i < t.nodes.len() {
            let v = read_value(&t.nodes, &t.end, &mut r, i)?;
            fields.push((t.nodes[i].name.clone(), v));
            i = t.end[i];
        }
        Ok(Value::Obj(fields))
    }
}

fn read_type(
    r: &mut Reader,
    version: u32,
    type_tree: bool,
    is_ref: bool,
) -> Result<(SerializedType, TypeTree), Error> {
    let mut t = SerializedType {
        class_id: r.i32()?,
        ..Default::default()
    };
    if version >= 16 {
        t.stripped = r.bool()?;
    }
    if version >= 17 {
        t.script_type_index = r.i16()?;
    }
    if version >= 13 {
        // a script's hash, then the type's
        if (is_ref && t.script_type_index >= 0)
            || (version < 16 && t.class_id < 0)
            || (version >= 16 && t.class_id == 114)
        {
            r.skip(16)?;
        }
        t.hash.copy_from_slice(r.bytes(16)?);
    }
    let mut tree = TypeTree::default();
    if type_tree {
        if version >= 23 {
            tree = read_hashed_tree(r)?.1;
        } else if version >= 12 || version == 10 {
            tree = read_tree(r, version)?;
        } else {
            return Err(Error::Format("old-style type trees not supported".into()));
        }
        if version >= 21 {
            if is_ref {
                r.cstr()?;
                r.cstr()?;
                r.cstr()?;
            } else {
                let n = r.i32()?;
                r.skip(4 * n.max(0) as usize)?;
            }
        }
    }
    Ok((t, tree))
}

/// A node's children are in the file's shared trees.
const SHARED: u8 = 32;
const MAX_SHARED_DEPTH: usize = 32;

#[derive(Default)]
struct TypeTree {
    nodes: Vec<TypeNode>,
    /// per node, its index into `hashes` when [`SHARED`]
    shared: Vec<u64>,
    hashes: Vec<Hash>,
}

impl TypeTree {
    fn expand(
        &self,
        shared: &HashMap<Hash, TypeTree>,
        depth: usize,
        out: &mut Vec<TypeNode>,
    ) -> Result<(), Error> {
        for (node, &index) in self.nodes.iter().zip(&self.shared) {
            out.push(node.clone());
            if node.type_flags & SHARED == 0 || self.hashes.is_empty() {
                continue;
            }
            let tree = self
                .hashes
                .get(index as usize)
                .and_then(|hash| shared.get(hash))
                .filter(|_| depth < MAX_SHARED_DEPTH)
                .ok_or_else(|| {
                    Error::Format(format!("the type tree of {} is missing", node.name))
                })?;
            let at = out.len();
            tree.expand(shared, depth + 1, out)?;
            if at < out.len() {
                // the shared tree's root is the node itself
                out.remove(at);
            }
            for child in &mut out[at..] {
                child.level = child.level.saturating_add(node.level);
            }
        }
        Ok(())
    }
}

/// Unity 6's: a hash and the tree's size, which leaves out a tree stored elsewhere.
fn read_hashed_tree(r: &mut Reader) -> Result<(Hash, TypeTree), Error> {
    let mut hash = Hash::default();
    hash.copy_from_slice(r.bytes(16)?);
    let size = r.u32()? as usize;
    let data = r.bytes(size)?;
    if size < 8 {
        return Ok((hash, TypeTree::default()));
    }
    let mut r = Reader::new(data, r.big_endian);
    if r.bytes(4)? != b"mhtt" {
        return Err(Error::Format("not a type tree".into()));
    }
    let version = r.u32()?;
    let mut tree = read_tree(&mut r, version)?;
    let count = r.u32()?;
    for _ in 0..count {
        let mut shared = Hash::default();
        shared.copy_from_slice(r.bytes(16)?);
        tree.hashes.push(shared);
    }
    Ok((hash, tree))
}

fn read_tree(r: &mut Reader, version: u32) -> Result<TypeTree, Error> {
    let n = r.i32()?;
    let sbuf_len = r.i32()?;
    let mut raw = Vec::with_capacity(n.clamp(0, 1 << 16) as usize);
    let mut shared = Vec::with_capacity(raw.capacity());
    for _ in 0..n {
        let version_ = r.u16()?;
        let level = r.u8()?;
        let type_flags = r.u8()?;
        let type_off = r.u32()?;
        let name_off = r.u32()?;
        let byte_size = r.i32()?;
        let index = r.i32()?;
        let meta_flag = r.i32()?;
        shared.push(if version >= 19 { r.u64()? } else { 0 });
        raw.push((
            version_, level, type_flags, type_off, name_off, byte_size, index, meta_flag,
        ));
    }
    let sbuf = r.bytes(sbuf_len.max(0) as usize)?;
    let nodes = raw
        .into_iter()
        .map(
            |(v, level, type_flags, to, no, byte_size, index, meta_flag)| TypeNode {
                version: v,
                level,
                type_flags,
                type_name: buffer_string(sbuf, to),
                name: buffer_string(sbuf, no),
                byte_size,
                index,
                meta_flag,
            },
        )
        .collect();
    Ok(TypeTree {
        nodes,
        shared,
        hashes: Vec::new(),
    })
}

const ALIGN: i32 = 0x4000;

fn read_value(nodes: &[TypeNode], end: &[usize], r: &mut Reader, i: usize) -> Result<Value, Error> {
    let n = &nodes[i];
    let mut align = n.meta_flag & ALIGN != 0;
    let next_is_array =
        i + 1 < nodes.len() && nodes[i + 1].type_name == "Array" && nodes[i + 1].level > n.level;
    let v = match n.type_name.as_str() {
        "SInt8" => Value::Int(r.i8()? as i64),
        "UInt8" => Value::UInt(r.u8()? as u64),
        // type-tree chars are one byte (vector<char> m_FontData)
        "char" if n.byte_size == 2 => Value::UInt(r.u16()? as u64),
        "char" => Value::UInt(r.u8()? as u64),
        "short" | "SInt16" => Value::Int(r.i16()? as i64),
        "UInt16" | "unsigned short" => Value::UInt(r.u16()? as u64),
        "int" | "SInt32" => Value::Int(r.i32()? as i64),
        "UInt32" | "unsigned int" | "Type*" => Value::UInt(r.u32()? as u64),
        "long long" | "SInt64" => Value::Int(r.i64()?),
        "UInt64" | "unsigned long long" | "FileSize" => Value::UInt(r.u64()?),
        "float" => Value::Float(r.f32()? as f64),
        "double" => Value::Float(r.f64()?),
        "bool" => Value::Bool(r.bool()?),
        "string" if next_is_array => Value::Str(r.aligned_string()?),
        "map" => {
            if nodes[i + 1].meta_flag & ALIGN != 0 {
                align = true;
            }
            let size = r.i32()?;
            let first = i + 4;
            let second = end[first];
            let mut pairs = Vec::with_capacity(size.max(0) as usize);
            for _ in 0..size {
                let a = read_value(nodes, end, r, first)?;
                let b = read_value(nodes, end, r, second)?;
                pairs.push((a, b));
            }
            Value::Map(pairs)
        }
        "TypelessData" => {
            let size = r.i32()?;
            Value::Bytes(r.bytes(size.max(0) as usize)?.to_vec())
        }
        _ if next_is_array => {
            if nodes[i + 1].meta_flag & ALIGN != 0 {
                align = true;
            }
            let size = r.i32()?;
            if size < 0 {
                return Err(Error::Format(format!("negative array size in {}", n.name)));
            }
            let elem = i + 3;
            let et = nodes.get(elem).map(|e| e.type_name.as_str()).unwrap_or("");
            if (et == "UInt8" || et == "SInt8" || (et == "char" && nodes[elem].byte_size == 1))
                && end[elem] == elem + 1
            {
                let b = r.bytes(size as usize)?.to_vec();
                if nodes[elem].meta_flag & ALIGN != 0 {
                    r.align(4);
                }
                Value::Bytes(b)
            } else if et == "float" && end[elem] == elem + 1 && nodes[elem].meta_flag & ALIGN == 0 {
                let mut v = Vec::with_capacity(size as usize);
                for _ in 0..size {
                    v.push(r.f32()?);
                }
                Value::Floats(v)
            } else if matches!(et, "unsigned int" | "UInt32" | "int" | "SInt32")
                && end[elem] == elem + 1
                && nodes[elem].meta_flag & ALIGN == 0
                && size as usize > crate::unity::value::WORDS_MIN
            {
                let mut v = Vec::with_capacity(size as usize);
                for _ in 0..size {
                    v.push(r.u32()?);
                }
                Value::Words(v)
            } else {
                if (size as usize) > r.remaining() + 1 && end[elem] > elem {
                    // every element is at least one byte unless it is an empty class
                    let min = nodes[elem..end[elem]].iter().any(|x| x.byte_size > 0);
                    if min {
                        return Err(Error::Format(format!(
                            "array {} size {size} past the object",
                            n.name
                        )));
                    }
                }
                let mut a = Vec::with_capacity((size as usize).min(1 << 16));
                for _ in 0..size {
                    a.push(read_value(nodes, end, r, elem)?);
                }
                Value::Array(a)
            }
        }
        _ => {
            let mut fields = Vec::new();
            let mut j = i + 1;
            while j < end[i] {
                let v = read_value(nodes, end, r, j)?;
                fields.push((nodes[j].name.clone(), v));
                j = end[j];
            }
            Value::Obj(fields)
        }
    };
    if align {
        r.align(4);
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(level: u8, name: &str, flags: u8) -> TypeNode {
        TypeNode {
            version: 1,
            level,
            type_flags: flags,
            type_name: "int".into(),
            name: name.into(),
            byte_size: 4,
            index: 0,
            meta_flag: 0,
        }
    }

    #[test]
    fn shared_type_trees_take_their_place_below_the_node() {
        let color = [7; 16];
        let inner = TypeTree {
            nodes: vec![node(0, "Base", 0), node(1, "r", 0), node(1, "g", 0)],
            shared: vec![0; 3],
            hashes: Vec::new(),
        };
        let tree = TypeTree {
            nodes: vec![
                node(0, "Base", 0),
                node(1, "color", SHARED),
                node(1, "after", 0),
            ],
            shared: vec![0; 3],
            hashes: vec![color],
        };
        let mut out = Vec::new();
        let shared = HashMap::from([(color, inner)]);
        tree.expand(&shared, 0, &mut out).unwrap();
        let listed: Vec<_> = out.iter().map(|n| (n.level, n.name.as_str())).collect();
        assert_eq!(
            listed,
            [
                (0, "Base"),
                (1, "color"),
                (2, "r"),
                (2, "g"),
                (1, "after")
            ]
        );
        assert!(tree.expand(&HashMap::new(), 0, &mut Vec::new()).is_err());
    }
}
