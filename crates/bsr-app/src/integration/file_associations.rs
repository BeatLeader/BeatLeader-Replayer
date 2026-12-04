use crate::platform::file_types;

pub(crate) use crate::platform::associations::State;
pub(crate) use crate::platform::file_types::{
    make_default, registered_quick, remove, set_up, startup_check, state, MAKE_DEFAULT_LABEL,
    MAKE_DEFAULT_TIP, OFFERS_BPLIST_DEFAULT,
};

/// `--register`, `--unregister`, `--assoc-state`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AssociationCommand {
    Register,
    Unregister,
    State,
}

impl AssociationCommand {
    /// As the `assoc` line names it.
    fn name(self) -> &'static str {
        match self {
            AssociationCommand::Register => "register",
            AssociationCommand::Unregister => "unregister",
            AssociationCommand::State => "assoc-state",
        }
    }
}

/// The start page's card and Set up / Remove exist where registering needs the user's consent.
pub(crate) fn registration_needs_consent() -> bool {
    file_types::REGISTRATION_NEEDS_CONSENT
}

/// Runs a command-line association command; returns the exit code.
pub(crate) fn run_command(command: AssociationCommand, instance: Option<&str>) -> i32 {
    let result = match command {
        AssociationCommand::Register => set_up(instance, false),
        AssociationCommand::Unregister => remove(),
        AssociationCommand::State => Ok(String::new()),
    };
    let current = state(instance);
    let rows: Vec<serde_json::Value> = current
        .rows
        .iter()
        .map(|row| serde_json::json!([row.what, row.state, row.here]))
        .collect();
    println!(
        "{}",
        serde_json::json!({"event": "assoc", "command": command.name(), "ok": result.is_ok(), "result": result.as_ref().map_or_else(|e| e.clone(), |o| o.clone()), "registered": current.registered, "registeredExe": current.registered_exe, "exe": current.exe, "rows": rows})
    );
    i32::from(result.is_err())
}
