//! Immutable assets shared by players on the same device. The host owns the cache; a weak registry lets existing
//! loaders find it without making the single-player API depend on a compositor. Mutable draw and instance buffers
//! never enter this cache. Eviction drops only the cache's handle; a player can continue using its own clone.

use std::{
    cell::RefCell,
    collections::HashMap,
    hash::{Hash, Hasher},
    rc::{Rc, Weak},
};
use wgpu::util::DeviceExt;

thread_local! { static CACHES: RefCell<Vec<Weak<RefCell<SharedAssets>>>> = const { RefCell::new(Vec::new()) }; }
const BUDGET: usize = 192 << 20;

pub struct SharedAssets {
    device: wgpu::Device,
    buffers: HashMap<(String, u64, usize), wgpu::Buffer>,
    textures: HashMap<(u64, String), wgpu::Texture>,
    pipelines: HashMap<String, wgpu::RenderPipeline>,
    bytes: usize,
    revision: Option<u64>,
    uploaded: std::collections::HashSet<(wgpu::Texture, u32)>,
    pub hits: u64,
    pub misses: u64,
}

pub fn hash(value: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

impl SharedAssets {
    pub fn new(device: &wgpu::Device) -> Rc<RefCell<Self>> {
        let cache = Rc::new(RefCell::new(Self {
            device: device.clone(),
            buffers: HashMap::new(),
            textures: HashMap::new(),
            pipelines: HashMap::new(),
            bytes: 0,
            revision: None,
            uploaded: Default::default(),
            hits: 0,
            misses: 0,
        }));
        CACHES.with_borrow_mut(|c| {
            c.retain(|w| w.strong_count() > 0);
            c.push(Rc::downgrade(&cache));
        });
        cache
    }

    fn room(&mut self, bytes: usize) {
        if self.bytes.saturating_add(bytes) > BUDGET {
            self.buffers.clear();
            self.textures.clear();
            self.pipelines.clear();
            self.uploaded.clear();
            self.bytes = 0;
        }
        self.bytes += bytes;
    }
}

fn find(device: &wgpu::Device) -> Option<Rc<RefCell<SharedAssets>>> {
    CACHES.with_borrow(|c| c.iter().filter_map(Weak::upgrade).find(|c| c.borrow().device == *device))
}

pub fn buffer(device: &wgpu::Device, label: &str, bytes: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    let cache = find(device);
    if cache.is_none() {
        return device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: bytes, usage });
    }
    let key = (format!("{label}:{usage:?}"), hash(bytes), bytes.len());
    if let Some(c) = &cache {
        let mut c = c.borrow_mut();
        if let Some(buffer) = c.buffers.get(&key) {
            let buffer = buffer.clone();
            c.hits += 1;
            return buffer;
        }
    }
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: bytes, usage });
    if let Some(c) = cache {
        let mut c = c.borrow_mut();
        c.room(bytes.len());
        c.misses += 1;
        c.buffers.insert(key, buffer.clone());
    }
    buffer
}

/// The asset revision is a hash of the complete object pack; texture names alone are not a content identity.
pub fn texture(device: &wgpu::Device, revision: u64, name: &str, bytes: usize, make: impl FnOnce() -> wgpu::Texture) -> wgpu::Texture {
    let cache = find(device);
    let key = (revision, name.to_owned());
    if let Some(c) = &cache {
        let mut c = c.borrow_mut();
        if let Some(t) = c.textures.get(&key) {
            let t = t.clone();
            c.hits += 1;
            return t;
        }
    }
    let texture = make();
    if let Some(c) = cache {
        let mut c = c.borrow_mut();
        c.room(bytes);
        c.misses += 1;
        c.textures.insert(key, texture.clone());
    }
    texture
}

pub fn pipeline(device: &wgpu::Device, key: &str) -> Option<wgpu::RenderPipeline> {
    let c = find(device)?;
    let mut c = c.borrow_mut();
    let p = c.pipelines.get(key)?.clone();
    c.hits += 1;
    Some(p)
}
pub fn store_pipeline(device: &wgpu::Device, key: String, pipeline: wgpu::RenderPipeline) {
    if let Some(c) = find(device) {
        let mut c = c.borrow_mut();
        c.room(16384);
        c.misses += 1;
        c.pipelines.insert(key, pipeline);
    }
}

pub fn with_revision<T>(device: &wgpu::Device, revision: u64, call: impl FnOnce() -> T) -> T {
    let cache = find(device);
    let previous = cache.as_ref().and_then(|c| c.borrow_mut().revision.replace(revision));
    let result = call();
    if let Some(c) = cache {
        c.borrow_mut().revision = previous;
    }
    result
}
pub fn revision(device: &wgpu::Device) -> Option<u64> {
    find(device).and_then(|c| c.borrow().revision)
}

/// The content revision of `bytes`, hashed only when the device has a shared cache.
pub fn content_revision(device: &wgpu::Device, bytes: &[u8]) -> u64 {
    if find(device).is_some() { hash(bytes) } else { 0 }
}

/// Returns true only for the first upload of a shared texture level. Unshared devices always upload.
pub fn upload(device: &wgpu::Device, texture: &wgpu::Texture, mip: u32) -> bool {
    find(device).is_none_or(|c| c.borrow_mut().uploaded.insert((texture.clone(), mip)))
}
