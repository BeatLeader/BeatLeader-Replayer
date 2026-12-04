use std::collections::HashMap;

use clap::CommandFactory;

use super::switches::Switches;

/// The command line split before clap sees it. A value always takes the next argument, whatever it looks like, and
/// unknown `--name value` pairs are page parameters, so clap gets only known switches, values attached.
#[derive(Default)]
pub(super) struct Arguments {
    pub(super) switches: Vec<String>,
    pub(super) page_parameters: Vec<(String, String)>,
    /// The last argument that is not a switch.
    pub(super) text: Option<String>,
    pub(super) link: Option<String>,
    /// Every argument after `--open`.
    pub(super) opened: Option<Vec<String>>,
    /// Reported once the switches before it parsed.
    pub(super) incomplete: Option<String>,
}

impl Arguments {
    pub(super) fn split(arguments: impl IntoIterator<Item = String>) -> Arguments {
        let known_switches = switch_names();
        let mut split = Arguments::default();
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                // Some launchers pass on their own end-of-options marker.
                "--" => continue,
                "--url" => {
                    match crate::platform::link_after_url_switch(arguments.next()) {
                        Some(link) => split.link = Some(link),
                        None => split.incomplete = Some("--url needs a link".into()),
                    }
                    break;
                }
                "--open" => {
                    split.opened = Some(arguments.by_ref().collect());
                    break;
                }
                _ => {}
            }
            let Some(name) = argument.strip_prefix("--") else {
                split.text = Some(argument);
                continue;
            };
            let takes_value = known_switches.get(name).copied();
            if takes_value == Some(false) {
                split.switches.push(argument);
                continue;
            }
            let Some(value) = arguments.next() else {
                split.incomplete = Some(format!("{argument} needs a value"));
                break;
            };
            if takes_value == Some(true) {
                split.switches.push(format!("--{name}={value}"));
            } else {
                split.page_parameters.push((name.to_owned(), value));
            }
        }
        split
    }
}

fn switch_names() -> HashMap<String, bool> {
    let mut command = Switches::command();
    command.build();
    command
        .get_arguments()
        .filter_map(|a| Some((a.get_long()?.to_owned(), a.get_action().takes_values())))
        .collect()
}
