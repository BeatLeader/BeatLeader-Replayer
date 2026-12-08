use super::*;

impl VivifyLoad {
    pub(super) fn pipeline_keys(&self) -> (Vec<PipeKey>, Vec<&'static str>, Vec<Option<String>>) {
        let mut keys: Vec<PipeKey> = Vec::new();
        let mut kinds: Vec<&'static str> = Vec::new();
        let mut labels: Vec<Option<String>> = Vec::new();
        for d in &self.renderer.draws {
            if self.renderer.skies.iter().any(|s| s.1 == d.instance) {
                continue;
            }
            keys.push(d.pipe_key(self.renderer.samples));
            kinds.push(if d.caster {
                "depth"
            } else if d.variant.is_some() {
                "variant"
            } else {
                "main"
            });
            labels.push(d.variant.as_ref().map(|(keys, masks)| {
                let sw = &self.renderer.pack.tables.materials[d.material].switches;
                let names = |m: u32| {
                    sw.iter()
                        .enumerate()
                        .filter(|(i, _)| m & (1 << i) != 0)
                        .map(|(_, s)| s.as_str())
                        .collect::<Vec<_>>()
                        .join("+")
                };
                format!(
                    "{} on {}",
                    names(*keys),
                    masks
                        .iter()
                        .map(|&m| if m == 0 { "-".to_string() } else { names(m) })
                        .collect::<Vec<_>>()
                        .join("|")
                )
            }));
        }
        for (bd, b) in self.renderer.blit_draws.iter().enumerate() {
            for f in self.renderer.blit_formats(bd) {
                keys.push(b.key(f));
                kinds.push("blit");
                labels.push(None);
            }
        }
        for (k, _, _, kind) in self.renderer.extra_key_draws() {
            keys.push(k);
            kinds.push(kind);
            labels.push(None);
        }
        let mut seen = std::collections::HashSet::new();
        let keep: Vec<bool> = keys.iter().map(|k| seen.insert(k.clone())).collect();
        let mut it = keep.iter();
        keys.retain(|_| *it.next().unwrap());
        let mut it = keep.iter();
        kinds.retain(|_| *it.next().unwrap());
        let mut it = keep.iter();
        labels.retain(|_| *it.next().unwrap());
        (keys, kinds, labels)
    }

    pub(super) fn report_wgsl(
        &mut self,
        keys: &[PipeKey],
        kinds: &[&'static str],
        labels: Vec<Option<String>>,
    ) {
        let size = |i: usize| {
            self.renderer.pack.tables.programs.get(i).map_or(0, |p| {
                let (v, f) = self.renderer.pack.wgsl(p);
                v.len() + f.len()
            })
        };
        let mut by_kind: std::collections::BTreeMap<&str, std::collections::BTreeSet<usize>> =
            Default::default();
        for (k, kind) in keys.iter().zip(kinds) {
            by_kind.entry(kind).or_default().insert(k.program);
        }
        let stat = |set: &mut dyn Iterator<Item = usize>| {
            let s: Vec<usize> = set.map(size).collect();
            serde_json::json!({"programs": s.len(), "bytes": s.iter().sum::<usize>(), "max": s.iter().max().copied().unwrap_or(0)})
        };
        let mut wgsl = serde_json::Map::new();
        for (kind, set) in &by_kind {
            wgsl.insert(kind.to_string(), stat(&mut set.iter().copied()));
        }
        let used: std::collections::BTreeSet<usize> = keys.iter().map(|k| k.program).collect();
        let n = self.renderer.pack.tables.programs.len();
        wgsl.insert(
            "unused".into(),
            stat(&mut (0..n).filter(|i| !used.contains(i))),
        );
        wgsl.insert("all".into(), stat(&mut (0..n)));
        let mut texts = std::collections::HashSet::new();
        wgsl.insert(
            "repeats".into(),
            stat(&mut (0..n).filter(|&i| {
                !texts.insert(
                    self.renderer
                        .pack
                        .wgsl(&self.renderer.pack.tables.programs[i]),
                )
            })),
        );
        let mut same = std::collections::HashSet::new();
        wgsl.insert(
            "repeatsReflection".into(),
            stat(&mut (0..n).filter(|&i| {
                let p = &self.renderer.pack.tables.programs[i];
                !same.insert((
                    self.renderer.pack.wgsl(p),
                    serde_json::to_string(&p.reflection).unwrap_or_default(),
                ))
            })),
        );
        let mut named = std::collections::HashSet::new();
        wgsl.insert(
            "repeatsShader".into(),
            stat(&mut (0..n).filter(|&i| {
                let p = &self.renderer.pack.tables.programs[i];
                !named.insert((self.renderer.pack.wgsl(p), p.shader.as_str()))
            })),
        );
        let mut variant_keys: std::collections::BTreeMap<String, usize> = Default::default();
        for l in labels.into_iter().flatten() {
            *variant_keys.entry(l).or_default() += 1;
        }
        self.key_stats = serde_json::json!({"wgsl": wgsl, "variantKeys": variant_keys});
    }

    pub(super) fn order_keys(
        &mut self,
        mut keys: Vec<PipeKey>,
        mut kinds: Vec<&'static str>,
        now: &dyn Fn() -> f64,
    ) {
        let tf = now();
        let mut first = self.renderer.key_first_uses(&keys, self.start_time);
        let mut index: HashMap<PipeKey, usize> = keys
            .iter()
            .enumerate()
            .map(|(i, k)| (k.clone(), i))
            .collect();
        for (k, f) in std::mem::take(&mut self.renderer.mirror_keys) {
            match index.get(&k) {
                Some(&i) => first[i] = first[i].min(f),
                None => {
                    index.insert(k.clone(), keys.len());
                    keys.push(k);
                    kinds.push("mirror");
                    first.push(f);
                }
            }
        }
        let mut order: Vec<usize> = (0..keys.len()).collect();
        order.sort_by(|&a, &b| first[a].total_cmp(&first[b]));
        self.gate = order
            .iter()
            .filter(|&&i| first[i] <= self.start_time)
            .count();
        self.keys = order.iter().map(|&i| keys[i].clone()).collect();
        self.key_kinds = order.iter().map(|&i| kinds[i]).collect();
        self.key_first = order.iter().map(|&i| first[i]).collect();
        self.first_use_ms = now() - tf;
    }
}
