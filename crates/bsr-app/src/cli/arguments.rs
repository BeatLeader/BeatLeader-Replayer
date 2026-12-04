use std::collections::HashMap;

use clap::CommandFactory;

use super::switches::Switches;

/// The command line split before clap sees it. A value is attached (`--name=value`) or else the next argument,
/// whatever it looks like, and unknown switches with their values are page parameters, so clap gets only known
/// switches, values attached.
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
            let Some(switch) = argument.strip_prefix("--") else {
                split.text = Some(argument);
                continue;
            };
            let (name, attached) = match switch.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (switch, None),
            };
            let takes_value = known_switches.get(name).copied();
            if takes_value == Some(false) {
                split.switches.push(argument);
                continue;
            }
            let Some(value) = attached.or_else(|| arguments.next()) else {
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

#[cfg(test)]
mod tests {
    use super::Arguments;

    fn split(line: &[&str]) -> Arguments {
        Arguments::split(line.iter().map(|s| (*s).to_owned()))
    }

    #[test]
    fn values_attached_or_next() {
        let split = split(&[
            "--dxc",
            "--offscreen",
            "--dxc=a=b",
            "--time",
            "12",
            "--jd=18.5",
            "link",
        ]);
        assert_eq!(split.switches, ["--dxc=--offscreen", "--dxc=a=b"]);
        assert_eq!(
            split.page_parameters,
            [("time".into(), "12".into()), ("jd".into(), "18.5".into())]
        );
        assert_eq!(split.text.as_deref(), Some("link"));
        assert!(split.incomplete.is_none());
    }

    #[test]
    fn flags_and_missing_values() {
        let split = split(&["--", "--offscreen", "--time"]);
        assert_eq!(split.switches, ["--offscreen"]);
        assert!(split.page_parameters.is_empty());
        assert_eq!(split.incomplete.as_deref(), Some("--time needs a value"));
    }
}
