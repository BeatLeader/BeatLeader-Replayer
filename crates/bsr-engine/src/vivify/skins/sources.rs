use super::*;

pub const MAX_CUSTOM_SOURCES: usize = 8;

pub struct CustomParts;

impl CustomParts {
    pub const SABER_LEFT: u32 = 1;
    pub const SABER_RIGHT: u32 = 2;
    pub const TRAIL_LEFT: u32 = 4;
    pub const TRAIL_RIGHT: u32 = 8;
    pub const NOTES: u32 = 16;
    pub const BOMBS: u32 = 32;
    pub const DEBRIS: u32 = 64;
    pub const WALLS: u32 = 128;
    pub const SABERS: u32 = Self::SABER_LEFT | Self::SABER_RIGHT;
    pub const TRAILS: u32 = Self::TRAIL_LEFT | Self::TRAIL_RIGHT;

    pub fn saber(hand: usize) -> u32 {
        if hand == 0 {
            Self::SABER_LEFT
        } else {
            Self::SABER_RIGHT
        }
    }

    pub fn trail(hand: usize) -> u32 {
        if hand == 0 {
            Self::TRAIL_LEFT
        } else {
            Self::TRAIL_RIGHT
        }
    }
}

impl CustomKind {
    pub fn parts(self) -> u32 {
        match self {
            CustomKind::Saber => CustomParts::SABERS | CustomParts::TRAILS,
            CustomKind::Note => CustomParts::NOTES | CustomParts::BOMBS | CustomParts::DEBRIS,
            CustomKind::Wall => CustomParts::WALLS,
        }
    }
}

#[derive(Clone)]
pub struct CustomSources {
    slots: [Option<(CustomKind, std::sync::Arc<ObjectSkins>)>; MAX_CUSTOM_SOURCES],
    masks: [u32; MAX_CUSTOM_SOURCES],
}

impl Default for CustomSources {
    fn default() -> Self {
        CustomSources {
            slots: std::array::from_fn(|_| None),
            masks: [u32::MAX; MAX_CUSTOM_SOURCES],
        }
    }
}

impl CustomSources {
    pub fn set(&mut self, source: usize, model: Option<(CustomKind, std::sync::Arc<ObjectSkins>)>) {
        if let Some(slot) = self.slots.get_mut(source) {
            *slot = model;
        }
    }

    pub fn set_parts(&mut self, source: usize, mask: u32) {
        if let Some(m) = self.masks.get_mut(source) {
            *m = mask;
        }
    }

    pub fn kind(&self, source: usize) -> Option<CustomKind> {
        self.slots.get(source)?.as_ref().map(|(kind, _)| *kind)
    }

    pub fn skins(&self, source: usize) -> Option<&ObjectSkins> {
        self.slots.get(source)?.as_ref().map(|(_, s)| &**s)
    }

    pub fn parts(&self, source: usize) -> u32 {
        match self.slots.get(source) {
            Some(Some((kind, _))) => self.masks[source] & kind.parts(),
            _ => 0,
        }
    }

    pub fn any(&self, parts: u32) -> bool {
        (0..MAX_CUSTOM_SOURCES).any(|k| self.parts(k) & parts != 0)
    }

    pub fn part(&self, part: u32) -> Option<(usize, &ObjectSkins)> {
        let k = (0..MAX_CUSTOM_SOURCES).find(|&k| self.parts(k) & part != 0)?;
        self.skins(k).map(|s| (k, s))
    }

    /// CustomSabersLite draws no trail for a saber without trails.
    pub fn trails(&self, hand: usize) -> Option<(usize, &[CustomTrail])> {
        self.part(CustomParts::trail(hand)).map(|(k, s)| {
            (
                k,
                s.custom_trails
                    .as_ref()
                    .map_or(&[][..], |c| c[hand.min(1)].as_slice()),
            )
        })
    }

    pub fn note(&self, gameplay: bsr_game::GameplayType) -> Option<(usize, &ObjectSkins)> {
        self.part(if gameplay == bsr_game::GameplayType::Bomb {
            CustomParts::BOMBS
        } else {
            CustomParts::NOTES
        })
    }

    pub fn instantiates(&self, source: usize) -> bool {
        self.kind(source) != Some(CustomKind::Saber)
            || self.parts(source) & CustomParts::SABERS != 0
    }
}

impl ObjectSkins {
    pub fn trail_counts(&self) -> [usize; 2] {
        self.custom_trails
            .as_ref()
            .map_or([0, 0], |c| [c[0].len(), c[1].len()])
    }

    pub fn supplies(&self, pack: &Pack) -> u32 {
        let mut parts = 0;
        if let Some(info) = &pack.tables.saber {
            for hand in 0..2 {
                if info.sides[hand]
                    .as_ref()
                    .is_some_and(|a| self.index.contains_key(a))
                {
                    parts |= CustomParts::saber(hand);
                }
                if self.trail_counts()[hand] > 0 {
                    parts |= CustomParts::trail(hand);
                }
            }
        }
        if let Some(c) = &self.custom_notes {
            if c.notes
                .iter()
                .chain(&c.chains)
                .chain(&c.chain_dots)
                .any(Option::is_some)
            {
                parts |= CustomParts::NOTES;
            }
            if c.bomb.is_some() {
                parts |= CustomParts::BOMBS;
            }
            if c.debris.iter().flatten().any(Option::is_some) {
                parts |= CustomParts::DEBRIS;
            }
        }
        if self.custom_walls.is_some() {
            parts |= CustomParts::WALLS;
        }
        parts
    }
}

pub fn custom_show(pack: &Pack) -> VivifyShow {
    use bsr_game::vivify::{AssignEvent, PrefabEvent};
    let mut show = VivifyShow::default();
    let Some(info) = &pack.tables.saber else {
        return show;
    };
    for asset in &info.auxiliary {
        show.prefabs.push(PrefabEvent {
            time: 0.0,
            asset: asset.clone(),
            id: None,
            tracks: Vec::new(),
            transform: Default::default(),
            destroyed: None,
        });
    }
    for (hand, slot) in [PrefabSlot::SaberA, PrefabSlot::SaberB]
        .into_iter()
        .enumerate()
    {
        if let Some(side) = &info.sides[hand] {
            show.assigns.push(AssignEvent {
                time: 0.0,
                ord: hand as u32,
                slot,
                tracks: Vec::new(),
                asset: Some(side.clone()),
                single: true,
                trail: None,
            });
        }
    }
    show
}
