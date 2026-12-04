//! The OS integration's neutral fronts (each system's side lives in `platform/`): file associations, the single running
//! instance and the requests forwarded to it, the system's media controls.

pub(crate) mod file_associations;
pub(crate) mod media_session;
pub(crate) mod requests;
pub(crate) mod single_instance;
