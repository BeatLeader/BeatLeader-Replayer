use bsr_shell_core::json::{obj_set, Json, Object};
use serde_json::Value;

/// The value as the shell's JSON: what `json::parse(&value.to_string())` gives, without the text.
pub(crate) fn shell_json(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(value) => Json::Bool(*value),
        Value::Number(number) => Json::Num(number.as_f64().unwrap_or_default()),
        Value::String(text) => Json::str(text),
        Value::Array(items) => Json::Arr(items.iter().map(shell_json).collect()),
        Value::Object(entries) => {
            let mut object = Object::with_capacity(entries.len());
            for (key, item) in entries {
                obj_set(&mut object, key, shell_json(item));
            }
            Json::Obj(object)
        }
    }
}
