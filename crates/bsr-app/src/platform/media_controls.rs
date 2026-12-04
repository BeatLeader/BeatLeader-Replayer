#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) enum Command {
    /// Play and pause both toggle.
    TogglePlay,
    /// One step forward (1) or backward (-1).
    Step(i32),
    Next,
    Previous,
    /// Seconds.
    SeekTo(f64),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) album: String,
    pub(crate) cover: Option<std::sync::Arc<Vec<u8>>>,
    pub(crate) time: f64,
    pub(crate) duration: f64,
    pub(crate) playing: bool,
    pub(crate) speed: f64,
}
