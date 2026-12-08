/// In the browser the scopes resolve later: None there.
pub(crate) fn scoped<T>(device: &wgpu::Device, f: impl FnOnce() -> T) -> (T, Option<String>) {
    use std::future::Future;
    let oom = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let v = f();
    let errors = [internal.pop(), validation.pop(), oom.pop()];
    let mut first = None;
    for e in errors {
        let mut e = std::pin::pin!(e);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        if let std::task::Poll::Ready(Some(err)) = e.as_mut().poll(&mut cx) {
            first.get_or_insert_with(|| err.to_string());
        }
    }
    (v, first)
}

pub(crate) fn one_line(s: &str) -> String {
    let parts: Vec<&str> = s
        .lines()
        .map(str::trim)
        .filter(|l| {
            !l.is_empty()
                && *l != "Caused by:"
                && *l != "Validation Error"
                && !l.starts_with("In Device::")
        })
        .collect();
    let codes: Vec<&str> = parts
        .iter()
        .filter_map(|l| l.find("error X").map(|i| &l[i..]))
        .collect();
    let text = match (codes.is_empty(), parts.first()) {
        (false, Some(first)) => format!(
            "{}: {}",
            first.split(':').next().unwrap_or(""),
            codes.join(" / ")
        ),
        _ => parts.join(" / "),
    };
    text.chars().take(600).collect()
}
