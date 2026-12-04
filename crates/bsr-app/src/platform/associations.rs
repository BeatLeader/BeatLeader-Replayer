/// One row of the Files tab's "Files and links".
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) struct Row {
    pub(crate) what: &'static str,
    pub(crate) state: String,
    pub(crate) here: bool,
}

/// What the system holds now.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// Set up / Remove exist on this system; macOS registers by the bundle.
    pub(crate) managed: bool,
    /// By any copy.
    pub(crate) registered: bool,
    pub(crate) registered_exe: Option<String>,
    /// The registered copy is another one, and it exists.
    pub(crate) other_copy: bool,
    /// The AppImage's file on Linux, the bundle on macOS.
    pub(crate) exe: String,
    pub(crate) rows: Vec<Row>,
    /// Make default's own words on this system (Windows 10's steps, macOS 11).
    pub(crate) note: String,
}
