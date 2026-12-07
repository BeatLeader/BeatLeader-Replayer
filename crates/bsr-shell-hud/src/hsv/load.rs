use std::str::FromStr;

use bsr_shell_core::json::{self, Json};
use bsr_shell_core::number::js_number;

use super::builtins::chain_head_fallback;
use super::read::{lenient_json, read_config};
use super::{Config, Judgment, Segment};

const HSV_VERSION: [f64; 3] = [3.0, 7.0, 4.0];

type Migration = ([f64; 3], fn(&mut Config));

const MIGRATIONS: [Migration; 6] = [
    ([2.0, 0.0, 0.0], migrate_2_0_0),
    ([2.0, 1.0, 0.0], migrate_2_1_0),
    ([2.0, 2.0, 3.0], migrate_2_2_3),
    ([3.0, 2.0, 0.0], migrate_3_2_0),
    ([3.0, 4.0, 0.0], migrate_3_4_0),
    ([3.0, 6.0, 0.0], migrate_3_6_0),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigState {
    Broken,
    Incompatible,
    ValidationFailed,
    NeedsMigration,
    Compatible,
    NewerVersion,
}

impl ConfigState {
    pub fn as_str(self) -> &'static str {
        match self {
            ConfigState::Broken => "Broken",
            ConfigState::Incompatible => "Incompatible",
            ConfigState::ValidationFailed => "ValidationFailed",
            ConfigState::NeedsMigration => "NeedsMigration",
            ConfigState::Compatible => "Compatible",
            ConfigState::NewerVersion => "NewerVersion",
        }
    }
}

impl FromStr for ConfigState {
    type Err = ();

    fn from_str(name: &str) -> Result<ConfigState, ()> {
        Ok(match name {
            "Broken" => ConfigState::Broken,
            "Incompatible" => ConfigState::Incompatible,
            "ValidationFailed" => ConfigState::ValidationFailed,
            "NeedsMigration" => ConfigState::NeedsMigration,
            "Compatible" => ConfigState::Compatible,
            "NewerVersion" => ConfigState::NewerVersion,
            _ => return Err(()),
        })
    }
}

/// A version comparison as the page subtracts the parts.
fn compare_versions(a: [f64; 3], b: [f64; 3]) -> f64 {
    let major = a[0] - b[0];
    if major != 0.0 {
        return major;
    }
    let minor = a[1] - b[1];
    if minor != 0.0 {
        return minor;
    }
    a[2] - b[2]
}

fn version_text(version: [f64; 3]) -> String {
    version
        .iter()
        .map(|part| js_number(*part))
        .collect::<Vec<_>>()
        .join(".")
}

/// Array.prototype.sort: stable, equal thresholds keep their order (none is NaN). An insertion sort: a config's lists
/// are short, and the engine package keeps no copy of the standard sort per list type.
fn sort_descending<T>(list: &mut [T], threshold: fn(&T) -> f64) {
    for i in 1..list.len() {
        let mut k = i;
        while k > 0 && threshold(&list[k - 1]) < threshold(&list[k]) {
            list.swap(k - 1, k);
            k -= 1;
        }
    }
}

const NOT_ORDERED: &str =
    "not correctly ordered; they should be ordered from highest to lowest threshold";

/// Err: a list is missing (the page throws).
fn validate(config: &Config) -> Result<Vec<String>, String> {
    let mut errors = Vec::new();
    let mut judgments = |list: &Option<Vec<Judgment>>, name: &str| -> Result<(), String> {
        let Some(list) = list else {
            return Err(format!("{name} is missing"));
        };
        if list.is_empty() {
            errors.push(format!(
                "{name}: the config contains no judgments; it should specify at least one"
            ));
            return Ok(());
        }
        if list
            .windows(2)
            .any(|pair| !(pair[0].threshold > pair[1].threshold))
        {
            errors.push(format!("{name}: {NOT_ORDERED}"));
        }
        if list[0].fade {
            errors.push(format!(
                "{name}: the first judgment cannot have fade set to true"
            ));
        }
        if let Some(pair) = list
            .windows(2)
            .find(|pair| pair[0].threshold == pair[1].threshold)
        {
            errors.push(format!(
                "{name}: a duplicate threshold ({})",
                js_number(pair[1].threshold)
            ));
        }
        Ok(())
    };
    judgments(&config.judgments, "judgments")?;
    judgments(&config.chain_head_judgments, "chainHeadJudgments")?;
    let segments = |errors: &mut Vec<String>,
                    list: &Option<Vec<Segment>>,
                    name: &str,
                    same: &dyn Fn(f64, f64) -> bool| {
        let Some(list) = list.as_ref().filter(|list| list.len() > 1) else {
            return;
        };
        if list
            .windows(2)
            .any(|pair| !(pair[0].threshold > pair[1].threshold))
        {
            errors.push(format!("{name}: {NOT_ORDERED}"));
            return;
        }
        if list
            .windows(2)
            .any(|pair| same(pair[0].threshold, pair[1].threshold))
        {
            errors.push(format!("{name}: a duplicate threshold"));
        }
    };
    let equal = |a: f64, b: f64| a == b;
    segments(
        &mut errors,
        &config.before_cut_angle_judgments,
        "beforeCutAngleJudgments",
        &equal,
    );
    segments(
        &mut errors,
        &config.accuracy_judgments,
        "accuracyJudgments",
        &equal,
    );
    segments(
        &mut errors,
        &config.after_cut_angle_judgments,
        "afterCutAngleJudgments",
        &equal,
    );
    let precision = config.time_dependence_decimal_precision;
    if precision < 0.0 || precision > 99.0 {
        errors.push("timeDependencyDecimalPrecision is outside the range 0 to 99".into());
    }
    let offset = config.time_dependence_decimal_offset;
    if offset < 0.0 || offset > 3.4028234663852886e38f64.log10() {
        errors.push("timeDependencyDecimalOffset value is outside the range 0 to 38".into());
    }
    // Mathf.Approximately
    let approximately =
        |a: f64, b: f64| (b - a).abs() < (1e-6 * a.abs().max(b.abs())).max(1.1754944e-38 * 8.0);
    segments(
        &mut errors,
        &config.time_dependence_judgments,
        "timeDependenceJudgments",
        &approximately,
    );
    Ok(errors)
}

fn config_state(config: &Config) -> ConfigState {
    let version = config.version();
    if compare_versions(version, HSV_VERSION) > 0.0 {
        return ConfigState::NewerVersion;
    }
    if compare_versions(version, MIGRATIONS[0].0) < 0.0 {
        return ConfigState::Incompatible;
    }
    if compare_versions(version, MIGRATIONS[MIGRATIONS.len() - 1].0) < 0.0 {
        return ConfigState::NeedsMigration;
    }
    match validate(config) {
        Ok(errors) if errors.is_empty() => ConfigState::Compatible,
        Ok(_) => ConfigState::ValidationFailed,
        Err(_) => ConfigState::Broken,
    }
}

fn migrate_2_0_0(config: &mut Config) {
    let passthrough = || {
        Some(vec![Segment {
            threshold: 0.0,
            text: Some("%s".into()),
        }])
    };
    config.before_cut_angle_judgments = passthrough();
    config.accuracy_judgments = passthrough();
    config.after_cut_angle_judgments = passthrough();
}

fn migrate_2_1_0(config: &mut Config) {
    let judgments = config.judgments.take().unwrap_or_default();
    config.judgments = Some(
        judgments
            .into_iter()
            .filter(|judgment| judgment.threshold == 110.0)
            .map(|judgment| Judgment {
                threshold: 115.0,
                ..judgment
            })
            .collect(),
    );
    if let Some(accuracy) = config.accuracy_judgments.take() {
        config.accuracy_judgments = Some(
            accuracy
                .into_iter()
                .filter(|segment| segment.threshold == 10.0)
                .map(|segment| Segment {
                    threshold: 15.0,
                    text: segment.text,
                })
                .collect(),
        );
    }
}

fn migrate_2_2_3(config: &mut Config) {
    config.do_intermediate_updates = true;
}

fn migrate_3_2_0(config: &mut Config) {
    if config.use_fixed_pos {
        config.fixed_position = Some(config.fixed_pos);
    }
}

fn migrate_3_4_0(config: &mut Config) {
    if config
        .chain_head_judgments
        .as_ref()
        .is_none_or(Vec::is_empty)
    {
        config.chain_head_judgments = Some(chain_head_fallback());
    }
}

fn migrate_3_6_0(config: &mut Config) {
    let mut judgments = config.judgments.take().unwrap_or_default();
    sort_descending(&mut judgments, |judgment| judgment.threshold);
    config.judgments = Some(judgments);
    let mut chain_head = config.chain_head_judgments.take().unwrap_or_default();
    sort_descending(&mut chain_head, |judgment| judgment.threshold);
    config.chain_head_judgments = Some(chain_head);
    if let Some(time_dependence) = &mut config.time_dependence_judgments {
        sort_descending(time_dependence, |segment| segment.threshold);
    }
}

fn migrate(config: &mut Config) {
    let version = config.version();
    for (to, migration) in MIGRATIONS {
        if compare_versions(to, version) < 0.0 {
            continue;
        }
        migration(config);
    }
    [config.major, config.minor, config.patch] = HSV_VERSION;
}

#[derive(Clone, Debug)]
pub struct Loaded {
    pub config: Option<Config>,
    pub state: ConfigState,
    pub error: Option<String>,
    pub warnings: Vec<String>,
    pub migrated: bool,
    pub from: Option<String>,
    pub usable: bool,
}

fn broken(error: String) -> Loaded {
    Loaded {
        config: None,
        state: ConfigState::Broken,
        error: Some(error),
        warnings: Vec::new(),
        migrated: false,
        from: None,
        usable: false,
    }
}

/// A `Json::Str` is the config's text, read leniently.
pub fn load_config(value: &Json) -> Loaded {
    match value {
        Json::Str(text) => match json::parse(&lenient_json(text)) {
            Ok(document) => load_document(&document),
            Err(error) => broken(format!("not valid JSON: {error}")),
        },
        other => load_document(other),
    }
}

/// [`load_config`] on a parsed config's JSON, where a string is no text to read.
pub fn load_document(json: &Json) -> Loaded {
    let mut config = match read_config(json) {
        Ok(config) => config,
        Err(error) => return broken(error),
    };
    let mut state = config_state(&config);
    let mut from = None;
    if state == ConfigState::NeedsMigration {
        from = Some(version_text(config.version()));
        migrate(&mut config);
        state = config_state(&config);
    }
    let warnings = validate(&config).unwrap_or_else(|error| vec![error]);
    Loaded {
        usable: state == ConfigState::Compatible,
        config: Some(config),
        state,
        error: None,
        warnings,
        migrated: from.is_some(),
        from,
    }
}

pub fn state_description(state: ConfigState, config: Option<&Config>) -> String {
    version_state_description(state, config.map(Config::version))
}

/// [`state_description`] of a config of `version`.
pub fn version_state_description(state: ConfigState, version: Option<[f64; 3]>) -> String {
    let version = version.map_or_else(String::new, version_text);
    match state {
        ConfigState::NewerVersion => format!("Config is too new. Targets version {version}"),
        ConfigState::Compatible => format!("OK - {version}"),
        ConfigState::NeedsMigration => {
            format!("Config made for HSV {version}. Migration possible.")
        }
        ConfigState::ValidationFailed => "Validation failed, please check the file again.".into(),
        ConfigState::Incompatible if version == "0.0.0" => {
            "Config version is missing or set as 0.0.0".into()
        }
        ConfigState::Incompatible => format!("Config is too old. Targets version {version}"),
        ConfigState::Broken => "Invalid config. Not selectable...".into(),
    }
}
