use crate::custom_models::{Host, ModelError, ModelKind};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Started {
    latest: u64,
    used: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Adds {
    count: u64,
    started: [Started; 3],
    lines: [Option<(String, bool)>; 3],
}

impl Adds {
    pub fn start(&mut self, kind: ModelKind, line: String) -> u64 {
        self.count += 1;
        self.started[kind as usize].latest = self.count;
        self.lines[kind as usize] = Some((line, false));
        self.count
    }

    pub fn failed(&mut self, kind: ModelKind, error: String) {
        self.lines[kind as usize] = Some((error, true));
    }

    pub fn kept(&mut self, kind: ModelKind, add: u64, kept: bool, host: Host) -> bool {
        let started = &mut self.started[kind as usize];
        if add == started.latest {
            self.lines[kind as usize] =
                (!kept).then(|| (ModelError::NotKept.text(kind, host), false));
        }
        let used = add > started.used;
        if used {
            started.used = add;
        }
        used
    }

    pub fn line(&self, kind: ModelKind) -> Option<&(String, bool)> {
        self.lines[kind as usize].as_ref()
    }
}
