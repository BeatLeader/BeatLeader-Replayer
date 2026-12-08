use std::collections::HashMap;
use std::rc::Rc;

use super::builder::{push_unique, Builder, PendingPass};
use crate::pack::{PassEntry, Program};
use crate::shader::{glsl, ShaderDesc};
use crate::{class, shader, AssetBundle, ObjRef};

pub(crate) struct ShaderPrograms {
    pub desc: ShaderDesc,
    pub blob: Option<shader::PlatformBlob>,
}

impl<'a> Builder<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pass_variants(
        &mut self,
        sref: ObjRef,
        win: &ShaderPrograms,
        p: &shader::PassDesc,
        base: usize,
        saved: &[String],
        switchable: &[String],
        switches: &mut Vec<String>,
    ) -> Vec<crate::pack::PassVariant> {
        if switchable.is_empty()
            || !self
                .out
                .programs
                .get(base)
                .is_some_and(|x| x.reflection.d3d)
        {
            return Vec::new();
        }
        let used: std::collections::BTreeSet<&str> = p
            .variants
            .iter()
            .flat_map(|v| v.keywords.iter().map(String::as_str))
            .collect();
        let keys: Vec<String> = switchable
            .iter()
            .filter(|k| used.contains(k.as_str()))
            .cloned()
            .collect();
        if keys.is_empty() || keys.len() > 4 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for mask in 0u32..(1 << keys.len()) {
            let on: Vec<String> = keys
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, k)| k.clone())
                .collect();
            let mut kw: Vec<String> = saved
                .iter()
                .filter(|k| !switchable.contains(k))
                .cloned()
                .collect();
            kw.extend(on.iter().cloned());
            kw.push("DIRECTIONAL".into());
            kw.push("LIGHTPROBE_SH".into());
            match self.dxbc_pass(sref, win, p, &kw) {
                Ok((program, _)) => out.push(crate::pack::PassVariant { on, program }),
                Err(why) => {
                    push_unique(&mut self.out.log, format!("{} keywords {on:?}: {why}; that combination draws the saved keywords' program", win.desc.name));
                    out.push(crate::pack::PassVariant { on, program: base });
                }
            }
        }
        if out.iter().all(|v| v.program == base) {
            return Vec::new();
        }
        for k in keys {
            push_unique(switches, k);
        }
        switches.sort();
        out
    }

    fn android_shader(&mut self, shader_ref: ObjRef) -> Option<Rc<ShaderPrograms>> {
        if let Some(s) = self.android_cache.get(&shader_ref.1) {
            return s.clone();
        }
        if self.android.is_none() {
            let bytes = self.android_src?;
            let t0 = (self.now)();
            let b = crate::unity::bundle::Bundle::parse_nodes(bytes, &crate::keep_serialized);
            let t1 = (self.now)();
            let ab = b
                .and_then(|b| AssetBundle::from_bundle(b, &crate::keep_serialized))
                .map_err(|e| e.to_string());
            if let Err(e) = &ab {
                self.out.log.push(format!("Android bundle: {e}"));
            }
            self.android_ms = Some((t1 - t0, (self.now)() - t1));
            self.android = Some(ab);
        }
        let a = self.android.as_ref()?.as_ref().ok()?;
        let map = self.android_shaders.get_or_insert_with(|| {
            a.objects()
                .filter(|(_, o)| o.class_id == class::SHADER)
                .map(|(fi, o)| (o.path_id, (fi, o.path_id)))
                .collect()
        });
        let s = map
            .get(&shader_ref.1)
            .copied()
            .and_then(|r| a.read(r).ok())
            .map(|v| {
                let blob = shader::platform_blobs(&v)
                    .unwrap_or_default()
                    .into_iter()
                    .find(|b| b.platform == shader::PLATFORM_GLES3);
                Rc::new(ShaderPrograms {
                    desc: ShaderDesc::from_value(&v),
                    blob,
                })
            });
        self.android_cache.insert(shader_ref.1, s.clone());
        s
    }

    pub(super) fn windows_shader(&mut self, shader_ref: ObjRef) -> Option<Rc<ShaderPrograms>> {
        if let Some(s) = self.windows_cache.get(&shader_ref.1) {
            return s.clone();
        }
        let s = self.win.read(shader_ref).ok().map(|v| {
            let blob = shader::platform_blobs(&v)
                .unwrap_or_default()
                .into_iter()
                .find(|b| b.platform == shader::PLATFORM_D3D11);
            Rc::new(ShaderPrograms {
                desc: ShaderDesc::from_value(&v),
                blob,
            })
        });
        self.windows_cache.insert(shader_ref.1, s.clone());
        s
    }

    /// An identical program (another variant compiling to the same code, or a shader copy) is
    /// shared; the first shader's name labels it.
    fn push_program(&mut self, shader: &str, converted: crate::pack::Converted) -> usize {
        let reflection = serde_json::to_string(&converted.reflection).unwrap_or_default();
        let key = (
            converted.vertex_wgsl,
            converted.fragment_wgsl,
            converted.compute_wgsl,
            reflection,
        );
        if let Some(&i) = self.program_texts.get(&key) {
            return i;
        }
        let vertex = self.writer.blob(key.0.as_bytes());
        let fragment = self.writer.blob(key.1.as_bytes());
        let compute = (!key.2.is_empty()).then(|| self.writer.blob(key.2.as_bytes()));
        self.out.programs.push(Program {
            shader: shader.to_string(),
            vertex,
            fragment,
            compute,
            reflection: converted.reflection,
        });
        let i = self.out.programs.len() - 1;
        self.program_texts.insert(key, i);
        i
    }

    pub(super) fn dxbc_pass(
        &mut self,
        sref: ObjRef,
        win: &ShaderPrograms,
        pass: &shader::PassDesc,
        enabled: &[String],
    ) -> Result<(usize, Vec<String>), String> {
        let blob = win.blob.as_ref().ok_or("no D3D11 programs")?;
        let mono: Vec<shader::Variant> = pass
            .variants
            .iter()
            .filter(|v| !v.keywords.iter().any(|k| shader::is_stereo_keyword(k)))
            .cloned()
            .collect();
        let tess = if mono
            .iter()
            .any(|v| v.stage == "hull" || v.stage == "domain")
        {
            let hs = shader::pick_variant(&mono, "hull", &[shader::gpu::DX11_HULL_SM50], enabled)
                .ok_or("no D3D11 hull variant")?;
            let ds =
                shader::pick_variant(&mono, "domain", &[shader::gpu::DX11_DOMAIN_SM50], enabled)
                    .ok_or("no D3D11 domain variant")?;
            Some((hs, ds))
        } else {
            None
        };
        let vs = shader::pick_variant(
            &mono,
            "vertex",
            &[shader::gpu::DX11_VERTEX_SM40, shader::gpu::DX11_VERTEX_SM50],
            enabled,
        )
        .ok_or("no D3D11 vertex variant")?;
        let ps = shader::pick_variant(
            &mono,
            "fragment",
            &[shader::gpu::DX11_PIXEL_SM40, shader::gpu::DX11_PIXEL_SM50],
            enabled,
        )
        .ok_or("no D3D11 pixel variant")?;
        let gs = if mono.iter().any(|v| v.stage == "geometry") {
            Some(
                shader::pick_variant(
                    &mono,
                    "geometry",
                    &[
                        shader::gpu::DX11_GEOMETRY_SM40,
                        shader::gpu::DX11_GEOMETRY_SM50,
                    ],
                    enabled,
                )
                .ok_or("no D3D11 geometry variant")?,
            )
        } else {
            None
        };
        let key = (
            sref.1,
            vs.blob_index,
            ps.blob_index,
            gs.map(|g| g.blob_index),
            tess.map(|(hs, ds)| (hs.blob_index, ds.blob_index)),
        );
        let mut keywords = vs.keywords.clone();
        keywords.extend(
            ps.keywords
                .iter()
                .filter(|k| !vs.keywords.contains(k))
                .cloned(),
        );
        if let Some(r) = self.dxbc_index.get(&key) {
            return r.clone().map(|i| (i, keywords));
        }
        let t0 = (self.now)();
        let res = (|| -> Result<crate::pack::Converted, String> {
            let code = |v: &shader::Variant| -> Result<Vec<u8>, String> {
                let raw = blob.entry(v.blob_index).ok_or("subprogram missing")?;
                let sp = shader::parse_subprogram(raw).map_err(|e| e.to_string())?;
                shader::dxbc_container(&sp.code)
                    .map(|c| c.to_vec())
                    .ok_or_else(|| "no DXBC container".to_string())
            };
            let params = |v: &shader::Variant| -> Result<crate::shader::dxbc::Params, String> {
                match (&v.params, v.param_blob) {
                    // Unity 2019: inline; 2021.2+: a platform blob entry + the stage's common
                    // parameters
                    (Some(p), _) => crate::shader::dxbc::params_2019(p, &|i| pass.name_of(i)),
                    (None, Some(pb)) => crate::shader::dxbc::params_2021(
                        blob.entry(pb).ok_or("parameter entry missing")?,
                        v.common.as_deref(),
                        &|i| pass.name_of(i),
                    ),
                    (None, None) => Err("no parameters".to_string()),
                }
            };
            match (tess, gs) {
                (Some((hs, ds)), gs) => {
                    let (gc, gp) = match gs {
                        Some(gs) => (Some(code(gs)?), Some(params(gs)?)),
                        None => (None, None),
                    };
                    crate::shader::dxbc::convert_dxbc_tess(
                        &code(vs)?,
                        &code(hs)?,
                        &code(ds)?,
                        gc.as_deref(),
                        &code(ps)?,
                        &params(vs)?,
                        &params(hs)?,
                        &params(ds)?,
                        gp.as_ref(),
                        &params(ps)?,
                    )
                    .map_err(|e| format!("tessellation (WebGPU has none), not emulated: {e}"))
                }
                // "(WebGPU has none)": the GLSL path refuses these stages too
                (None, Some(gs)) => crate::shader::dxbc::convert_dxbc_geometry(
                    &code(vs)?,
                    &code(gs)?,
                    &code(ps)?,
                    &params(vs)?,
                    &params(gs)?,
                    &params(ps)?,
                )
                .map_err(|e| format!("geometry stage (WebGPU has none), not emulated: {e}")),
                (None, None) => crate::shader::dxbc::convert_dxbc(
                    &code(vs)?,
                    &code(ps)?,
                    &params(vs)?,
                    &params(ps)?,
                )
                .map_err(|e| e.to_string()),
            }
        })();
        self.dxbc_ms += (self.now)() - t0;
        let r = res.map(|converted| {
            self.out.stats.programs_ok += 1;
            self.out.stats.programs_dxbc += 1;
            self.push_program(&win.desc.name, converted)
        });
        self.dxbc_index.insert(key, r.clone());
        r.map(|i| (i, keywords))
    }

    pub(super) fn glsl_pass(
        &mut self,
        sref: ObjRef,
        pi: usize,
        enabled: &[String],
    ) -> Result<(usize, Vec<String>), String> {
        let a = self
            .android_shader(sref)
            .ok_or(if self.android_src.is_none() {
                "no Android bundle (GLSL)"
            } else {
                "shader not in the Android bundle"
            })?;
        let p = a
            .desc
            .subshaders
            .first()
            .and_then(|(_, ps)| ps.get(pi))
            .ok_or("the Android shader lacks the pass")?;
        let mono: Vec<shader::Variant> = p
            .variants
            .iter()
            .filter(|v| !v.keywords.iter().any(|k| shader::is_stereo_keyword(k)))
            .cloned()
            .collect();
        let pool = if mono.iter().any(|v| shader::gpu::is_gles(v.gpu_type)) {
            &mono
        } else {
            &p.variants
        };
        let var =
            shader::pick_variant(pool, "vertex", &[2, 3, 4], enabled).ok_or("no GLES variant")?;
        let key = (sref.1, var.blob_index);
        if let Some(r) = self.program_index.get(&key) {
            return r.clone().map(|i| (i, var.keywords.clone()));
        }
        let t0 = (self.now)();
        let code = a
            .blob
            .as_ref()
            .and_then(|g| g.entry(var.blob_index))
            .and_then(|raw| shader::parse_subprogram(raw).ok());
        let res = match code {
            Some(c) => {
                glsl::convert_gles3(&String::from_utf8_lossy(&c.code)).map_err(|e| e.to_string())
            }
            None => Err("no GLES program".to_string()),
        };
        self.convert_ms += (self.now)() - t0;
        let r = res.map(|converted| {
            self.out.stats.programs_ok += 1;
            self.out.stats.programs_glsl += 1;
            self.push_program(&a.desc.name, converted)
        });
        self.program_index.insert(key, r.clone());
        r.map(|i| (i, var.keywords.clone()))
    }

    pub fn resolve_pending(&mut self, pending: Vec<PendingPass>) {
        let mut inserted: HashMap<usize, usize> = HashMap::new();
        let glsl_only = self.shaders.as_deref() == Some("glsl");
        for p in pending {
            match self.glsl_pass(p.shader_ref, p.pass, &p.enabled) {
                Ok((program, keywords)) => {
                    if !glsl_only {
                        push_unique(
                            &mut self.out.stats.glsl_fallbacks,
                            format!("{} pass {}: {}", p.shader, p.pass, p.why),
                        );
                    }
                    let shift = inserted.entry(p.material).or_insert(0);
                    let m = &mut self.out.materials[p.material];
                    let at = (p.at + *shift).min(m.passes.len());
                    m.passes.insert(
                        at,
                        PassEntry {
                            program,
                            state: p.state,
                            light_mode: p.light_mode,
                            keywords,
                            variants: Vec::new(),
                        },
                    );
                    for g in m.grabs.iter_mut().skip(p.grabs_at) {
                        g.before += 1;
                    }
                    *shift += 1;
                }
                Err(glsl_why) => {
                    let both = if glsl_only {
                        glsl_why
                    } else {
                        format!("DXBC: {}; GLSL: {glsl_why}", p.why)
                    };
                    self.note_failure(&p.shader, p.pass, &both);
                    self.out.materials[p.material].problem =
                        Some(format!("pass {}: {both}", p.pass));
                }
            }
        }
    }

    pub(super) fn note_failure(&mut self, shader: &str, pass: usize, why: &str) {
        if self.failures.insert((shader.to_string(), pass)) {
            self.out.stats.programs_failed += 1;
            self.out.log.push(format!("{shader} pass {pass}: {why}"));
        }
    }
}
