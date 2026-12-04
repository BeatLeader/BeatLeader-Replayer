use bsr_shell_core::json::Json;

pub(crate) fn is_truthy(value: Option<&Json>) -> bool {
    value.is_some_and(Json::truthy)
}

/// JS `String(value || '')`.
pub(crate) fn text_or_empty(value: Option<&Json>) -> String {
    truthy_text(value).unwrap_or_default()
}

/// JS `value ? String(value) : undefined`.
pub(crate) fn truthy_text(value: Option<&Json>) -> Option<String> {
    value.filter(|value| value.truthy()).map(Json::to_js_string)
}
