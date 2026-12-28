use std::collections::BTreeMap;

use super::analyze::PsInput;

// WebGPU's default maxInterStageShaderVariables; a fragment front_facing input counts against it
const INTER_STAGE_VARIABLES: u32 = 16;

const COMPONENTS: [char; 4] = ['x', 'y', 'z', 'w'];

const FLAT: u32 = 1;

pub(super) struct PackedVaryings {
    places: BTreeMap<u32, [Option<(u32, usize)>; 4]>,
    pub(super) modes: Vec<u32>,
}

fn packing_mode(mode: u32) -> u32 {
    match mode {
        0 => 2,
        m => m,
    }
}

impl PackedVaryings {
    pub(super) fn new(
        ps_inputs: &BTreeMap<u32, PsInput>,
    ) -> Result<Option<PackedVaryings>, String> {
        if ps_inputs
            .iter()
            .all(|(&r, m)| m.system != 0 || r < INTER_STAGE_VARIABLES)
        {
            return Ok(None);
        }
        PackedVaryings::always(ps_inputs).map(Some)
    }

    pub(super) fn always(ps_inputs: &BTreeMap<u32, PsInput>) -> Result<PackedVaryings, String> {
        let user: Vec<(u32, &PsInput)> = ps_inputs
            .iter()
            .filter(|(_, m)| m.system == 0)
            .map(|(&r, m)| (r, m))
            .collect();
        let mut modes: Vec<u32> = user.iter().map(|(_, m)| packing_mode(m.mode)).collect();
        modes.sort_unstable();
        modes.dedup();
        let mut packed = PackedVaryings {
            places: BTreeMap::new(),
            modes: Vec::new(),
        };
        for mode in modes {
            let mut slot = 4;
            for (r, m) in user.iter().filter(|(_, m)| packing_mode(m.mode) == mode) {
                let place = packed.places.entry(*r).or_insert([None; 4]);
                for (c, p) in place.iter_mut().enumerate() {
                    if m.mask & (1 << c) == 0 {
                        continue;
                    }
                    if slot == 4 {
                        packed.modes.push(mode);
                        slot = 0;
                    }
                    *p = Some((packed.modes.len() as u32 - 1, slot));
                    slot += 1;
                }
            }
        }
        let available =
            INTER_STAGE_VARIABLES - u32::from(ps_inputs.values().any(|m| m.system == 9));
        if packed.modes.len() as u32 > available {
            return Err(format!(
                "pixel inputs need {} locations packed, {available} available",
                packed.modes.len()
            ));
        }
        Ok(packed)
    }

    fn is_flat(&self, location: u32) -> bool {
        self.modes[location as usize] == FLAT
    }

    pub(super) fn location_value(&self, location: u32, written: impl Fn(u32) -> bool) -> String {
        let flat = self.is_flat(location);
        let parts: Vec<String> = (0..4)
            .map(|slot| {
                let from = self.places.iter().find_map(|(&r, place)| {
                    place
                        .iter()
                        .position(|p| *p == Some((location, slot)))
                        .map(|c| (r, c))
                });
                match from.filter(|(r, _)| written(*r)) {
                    Some((r, c)) if flat => format!("o{r}.{}", COMPONENTS[c]),
                    Some((r, c)) => format!("bitcast<f32>(o{r}.{})", COMPONENTS[c]),
                    None if flat => "0u".into(),
                    None => "0.0f".into(),
                }
            })
            .collect();
        let ty = if flat { "u32" } else { "f32" };
        format!("vec4<{ty}>({})", parts.join(", "))
    }

    pub(super) fn register_value(&self, register: u32) -> String {
        let place = self.places.get(&register).copied().unwrap_or([None; 4]);
        let parts: Vec<String> = place
            .iter()
            .map(|p| match p {
                Some((l, slot)) if self.is_flat(*l) => format!("i.l{l}.{}", COMPONENTS[*slot]),
                Some((l, slot)) => format!("bitcast<u32>(i.l{l}.{})", COMPONENTS[*slot]),
                None => "0u".into(),
            })
            .collect();
        format!("vec4<u32>({})", parts.join(", "))
    }
}
