use crate::platform::associations::State;

pub(crate) use crate::platform::fallbacks::{MAKE_DEFAULT_LABEL, MAKE_DEFAULT_TIP};

pub(crate) const REGISTRATION_NEEDS_CONSENT: bool = false;
pub(crate) const OFFERS_BPLIST_DEFAULT: bool = false;

const NOT_HERE: &str = "not on this system";

pub(crate) fn state(_instance: Option<&str>) -> State {
    State::default()
}

pub(crate) fn set_up(_instance: Option<&str>, _bplist_default: bool) -> Result<String, String> {
    Err(NOT_HERE.into())
}

pub(crate) fn remove() -> Result<String, String> {
    Err(NOT_HERE.into())
}

pub(crate) fn make_default(_bplist: bool) -> Result<String, String> {
    Err(NOT_HERE.into())
}

pub(crate) fn startup_check(_instance: Option<&str>) -> Option<String> {
    None
}

pub(crate) fn registered_quick() -> bool {
    false
}
