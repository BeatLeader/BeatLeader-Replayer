/// Windows runs the scheme's command `"<exe>" --url "%1"`, and quotes or a trailing backslash in a link would split %1
/// into several arguments: the link is everything after the first `--url` token of the raw command line, one pair of
/// quotes stripped.
pub(super) fn link_after_url_switch(command_line: &str) -> Option<String> {
    const SWITCH: &str = "--url";
    let line = command_line.trim_start();
    let after_program = if let Some(quoted) = line.strip_prefix('"') {
        quoted.find('"').map_or("", |i| &quoted[i + 1..])
    } else {
        line.find([' ', '\t']).map_or("", |i| &line[i..])
    };
    let mut from = 0;
    while let Some(i) = after_program[from..].find(SWITCH) {
        let at = from + i;
        let blank_before = at == 0 || after_program[..at].ends_with([' ', '\t']);
        let after = &after_program[at + SWITCH.len()..];
        if blank_before && after.starts_with([' ', '\t']) {
            let link = after.trim();
            let link = link
                .strip_prefix('"')
                .map(|x| x.strip_suffix('"').unwrap_or(x))
                .unwrap_or(link);
            return (!link.is_empty()).then(|| link.to_owned());
        }
        from = at + SWITCH.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::link_after_url_switch as link;

    #[test]
    fn the_raw_link() {
        assert_eq!(
            link(
                r#""C:\Apps\Beat Saber Replayer.exe" --url "beatleader-replays://open?scoreId=1""#
            )
            .as_deref(),
            Some("beatleader-replays://open?scoreId=1")
        );
        assert_eq!(
            link(r#"C:\a\bsr-app.exe --url beatleader-replays://open?scoreId=1"#).as_deref(),
            Some("beatleader-replays://open?scoreId=1")
        );
        assert_eq!(link(r#""C:\x --url y\app.exe" --instance-name p --url "beatleader-replays://open?a=1" --set x"#).as_deref(), Some(r#"beatleader-replays://open?a=1" --set x"#), "the rest is the link's (refused by the whitelist: a quote)");
        assert_eq!(
            link(r#""C:\a.exe" --url "beatleader-replays://open?x=a\"" "#).as_deref(),
            Some(r#"beatleader-replays://open?x=a\""#)
        );
        assert_eq!(link(r#""C:\a.exe" --urlx y"#), None);
        assert_eq!(link(r#""C:\a.exe" --url"#), None);
        assert_eq!(link(r#""C:\a.exe" --open "C:\r.bsor""#), None);
    }
}
