//! One running app per user: a later launch forwards its link or files to the running app and exits. The receiver
//! re-checks them as its own command line, so forwarding adds no trust. Automated runs only take part with
//! `--instance-name <n>` (`default`: the real one).

use std::sync::Mutex;

use super::requests::{encode, Request};
pub(crate) use crate::platform::Claim;
use crate::platform::Incoming;

const DEFAULT_INSTANCE: &str = "default";
const MAX_NAME_LENGTH: usize = 32;

static INCOMING: Mutex<Vec<Incoming>> = Mutex::new(Vec::new());

fn push(incoming: Incoming) {
    if let Ok(mut queue) = INCOMING.lock() {
        queue.push(incoming);
    }
}

/// The requests forwarded since the last call.
pub(crate) fn take_incoming() -> Vec<Incoming> {
    INCOMING
        .lock()
        .map(|mut queue| std::mem::take(&mut *queue))
        .unwrap_or_default()
}

/// None for `default`, else a test instance's own name.
fn test_instance_name(name: &str) -> Result<Option<String>, String> {
    if name == DEFAULT_INSTANCE {
        return Ok(None);
    }
    let valid = !name.is_empty()
        && name.len() <= MAX_NAME_LENGTH
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    valid.then(|| Some(name.to_owned())).ok_or_else(|| {
        format!("--instance-name {name}: letters, digits and _ (at most 32), or default")
    })
}

/// Takes the instance, or forwards `requests` to the running one when `forward`.
pub(crate) fn claim(name: Option<&str>, requests: &[Request], forward: bool) -> Claim {
    let test_name = match name.map(test_instance_name).transpose() {
        Ok(test_name) => test_name.flatten(),
        Err(e) => return Claim::Alone(e),
    };
    let cwd = std::env::current_dir().ok();
    let messages: Vec<String> = if requests.is_empty() {
        vec![encode(&Request::Activate, cwd.as_deref())]
    } else {
        requests.iter().map(|r| encode(r, cwd.as_deref())).collect()
    };
    crate::platform::claim_instance(test_name.as_deref(), &messages, forward, push)
}

#[cfg(test)]
mod tests {
    use super::test_instance_name;

    #[test]
    fn instance_names() {
        assert_eq!(test_instance_name("default"), Ok(None));
        assert_eq!(test_instance_name("links1"), Ok(Some("links1".into())));
        assert!(
            test_instance_name("1x").is_err()
                && test_instance_name("a/b").is_err()
                && test_instance_name("").is_err()
                && test_instance_name(&"a".repeat(33)).is_err()
        );
    }
}
