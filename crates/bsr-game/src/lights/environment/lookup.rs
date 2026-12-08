use super::super::env::Env;
use super::super::NodeRef;
use super::{EnvObject, GAME_CORE};
use std::collections::HashMap;

/// GetAllGameObjects in the order measured against Chroma's own list: the ring clones newest first
pub(crate) fn object_ids(env: &Env, scene: &str) -> Vec<EnvObject> {
    let n = env.nodes.len();
    let mut ids: Vec<Option<String>> = vec![None; n];
    let mut root_index = 0;
    let mut scene_list: Vec<(i64, usize, EnvObject)> = Vec::new();
    fn visit(
        env: &Env,
        i: u32,
        id: String,
        key: i64,
        out: &mut Vec<(i64, usize, EnvObject)>,
        ids: &mut Vec<Option<String>>,
    ) {
        let k = env.ex(i)["goId"].as_i64().unwrap_or(key);
        let seq = out.len();
        out.push((
            k,
            seq,
            EnvObject {
                id: id.clone(),
                node: NodeRef::scene(i),
            },
        ));
        ids[i as usize] = Some(id.clone());
        for (s, &c) in env.nodes[i as usize].children.iter().enumerate() {
            visit(
                env,
                c,
                format!("{id}.[{s}]{}", env.nodes[c as usize].name),
                k,
                out,
                ids,
            );
        }
    }
    for i in 0..n as u32 {
        let node = &env.nodes[i as usize];
        if node.parent.is_some() || node.template {
            continue;
        }
        let id = format!("{scene}.[{root_index}]{}", node.name);
        root_index += 1;
        visit(env, i, id, 0, &mut scene_list, &mut ids);
    }
    scene_list.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut created: Vec<EnvObject> = Vec::new();
    let mut core_roots: Vec<(String, u32)> = Vec::new();
    let mut core_index = 1;
    let mut child_count: HashMap<u32, usize> = HashMap::new();
    for (k, inst) in env.instances.iter().enumerate() {
        let instance = k as u32 + 1;
        let name = format!("{}(Clone)", env.nodes[inst.template as usize].name);
        match inst.parent {
            Some(p) => {
                let sib = child_count
                    .entry(p)
                    .or_insert(env.nodes[p as usize].children.len());
                let id = format!(
                    "{}.[{}]{name}",
                    ids[p as usize].clone().unwrap_or_default(),
                    *sib
                );
                *sib += 1;
                let mut sub = vec![EnvObject {
                    id: id.clone(),
                    node: NodeRef {
                        instance,
                        node: inst.template,
                    },
                }];
                subtree_ids(env, instance, inst.template, &id, &mut sub);
                created.extend(sub);
            }
            None => {
                let id = format!("{GAME_CORE}.[{core_index}]{name}");
                core_index += 1;
                created.push(EnvObject {
                    id: id.clone(),
                    node: NodeRef {
                        instance,
                        node: inst.template,
                    },
                });
                core_roots.push((id, instance));
            }
        }
    }
    let mut out: Vec<EnvObject> = created.into_iter().rev().collect();
    out.extend(scene_list.into_iter().map(|x| x.2));
    for (id, instance) in core_roots.iter().rev() {
        let inst = &env.instances[*instance as usize - 1];
        subtree_ids(env, *instance, inst.template, id, &mut out);
    }
    out
}

/// GetChildRecursive below `node` of `instance`: pre-order `parent.[sibling]Name`.
pub(super) fn subtree_ids(
    env: &Env,
    instance: u32,
    node: u32,
    prefix: &str,
    out: &mut Vec<EnvObject>,
) {
    for (s, &c) in env.nodes[node as usize].children.iter().enumerate() {
        let id = format!("{prefix}.[{s}]{}", env.nodes[c as usize].name);
        out.push(EnvObject {
            id: id.clone(),
            node: NodeRef { instance, node: c },
        });
        subtree_ids(env, instance, c, &id, out);
    }
}

#[cfg(test)]
pub(crate) fn lookup(
    objs: &[EnvObject],
    searchable: usize,
    id: &str,
    method: &str,
) -> Option<Vec<usize>> {
    Lookups::default()
        .get(objs, searchable, id, method)
        .map(<[usize]>::to_vec)
}

/// LookupID.Get over the first `searchable` ids, cached per (id, method).
#[derive(Default)]
pub(super) struct Lookups {
    pub(super) cache: HashMap<(String, String), Option<Lookup>>,
}

pub(super) struct Lookup {
    pub(super) matcher: Matcher,
    pub(super) scanned: usize,
    pub(super) found: Vec<usize>,
}

pub(super) enum Matcher {
    Regex(regex::Regex),
    Fancy(fancy_regex::Regex),
    Exact,
    Contains,
    StartsWith,
    EndsWith,
}

impl Lookups {
    pub(super) fn get(
        &mut self,
        objs: &[EnvObject],
        searchable: usize,
        id: &str,
        method: &str,
    ) -> Option<&[usize]> {
        let entry = self
            .cache
            .entry((id.to_owned(), method.to_owned()))
            .or_insert_with(|| {
                let matcher = match method {
                    "Regex" => match regex::Regex::new(id) {
                        Ok(re) => Matcher::Regex(re),
                        Err(_) => Matcher::Fancy(fancy_regex::Regex::new(id).ok()?),
                    },
                    "Exact" => Matcher::Exact,
                    "Contains" => Matcher::Contains,
                    "StartsWith" => Matcher::StartsWith,
                    "EndsWith" => Matcher::EndsWith,
                    _ => return None,
                };
                Some(Lookup {
                    matcher,
                    scanned: 0,
                    found: Vec::new(),
                })
            });
        let n = searchable.min(objs.len());
        let failed = {
            let l = entry.as_mut()?;
            let mut failed = false;
            for (i, o) in objs.iter().enumerate().take(n).skip(l.scanned) {
                let s = o.id.as_str();
                let hit = match &l.matcher {
                    Matcher::Regex(re) => re.is_match(s),
                    Matcher::Fancy(re) => match re.is_match(s) {
                        Ok(hit) => hit,
                        Err(_) => {
                            failed = true;
                            break;
                        }
                    },
                    Matcher::Exact => s == id,
                    Matcher::Contains => s.contains(id),
                    Matcher::StartsWith => s.starts_with(id),
                    Matcher::EndsWith => s.ends_with(id),
                };
                if hit {
                    l.found.push(i);
                }
            }
            l.scanned = l.scanned.max(n);
            failed
        };
        if failed {
            *entry = None;
            return None;
        }
        let l = entry.as_ref()?;
        let k = l.found.partition_point(|&i| i < n);
        Some(&l.found[..k])
    }
}
