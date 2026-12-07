//! WHATWG URLs, as the page's URL: the `url` crate natively, the browser's own URL in wasm (the crate's IDNA and
//! Unicode normalization tables would be a fifth of a small package).

use crate::query::Params;

#[cfg(not(target_arch = "wasm32"))]
pub struct WebUrl(url::Url);

#[cfg(not(target_arch = "wasm32"))]
impl WebUrl {
    pub fn parse(text: &str) -> Option<WebUrl> {
        url::Url::parse(text).ok().map(WebUrl)
    }

    pub fn join(&self, relative: &str) -> Option<WebUrl> {
        self.0.join(relative).ok().map(WebUrl)
    }

    pub fn scheme(&self) -> String {
        self.0.scheme().to_owned()
    }

    /// `hostname`: None for an empty one.
    pub fn host(&self) -> Option<String> {
        self.0
            .host_str()
            .filter(|h| !h.is_empty())
            .map(str::to_owned)
    }

    pub fn path(&self) -> String {
        self.0.path().to_owned()
    }

    pub fn set_path(&mut self, path: &str) {
        self.0.set_path(path);
    }

    /// `search` without its '?'.
    pub fn query(&self) -> String {
        self.0.query().unwrap_or_default().to_owned()
    }

    pub fn set_query(&mut self, query: &str) {
        self.0.set_query(Some(query));
    }

    pub fn href(&self) -> String {
        self.0.to_string()
    }
}

/// web-sys' URL binding, declared here: web-sys and js-sys linked ~6 KB into packages that parse no URL.
#[cfg(target_arch = "wasm32")]
mod browser {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_name = URL)]
        pub type Url;

        #[wasm_bindgen(constructor, js_class = "URL", catch)]
        pub fn new(url: &str) -> Result<Url, JsValue>;

        #[wasm_bindgen(constructor, js_class = "URL", catch)]
        pub fn new_with_base(url: &str, base: &str) -> Result<Url, JsValue>;

        #[wasm_bindgen(method, getter, js_class = "URL")]
        pub fn href(this: &Url) -> String;

        #[wasm_bindgen(method, getter, js_class = "URL")]
        pub fn protocol(this: &Url) -> String;

        #[wasm_bindgen(method, getter, js_class = "URL")]
        pub fn hostname(this: &Url) -> String;

        #[wasm_bindgen(method, getter, js_class = "URL")]
        pub fn pathname(this: &Url) -> String;

        #[wasm_bindgen(method, setter, js_class = "URL")]
        pub fn set_pathname(this: &Url, value: &str);

        #[wasm_bindgen(method, getter, js_class = "URL")]
        pub fn search(this: &Url) -> String;

        #[wasm_bindgen(method, setter, js_class = "URL")]
        pub fn set_search(this: &Url, value: &str);
    }
}

#[cfg(target_arch = "wasm32")]
pub struct WebUrl(browser::Url);

#[cfg(target_arch = "wasm32")]
impl WebUrl {
    pub fn parse(text: &str) -> Option<WebUrl> {
        browser::Url::new(text).ok().map(WebUrl)
    }

    pub fn join(&self, relative: &str) -> Option<WebUrl> {
        browser::Url::new_with_base(relative, &self.0.href())
            .ok()
            .map(WebUrl)
    }

    pub fn scheme(&self) -> String {
        let protocol = self.0.protocol();
        protocol.strip_suffix(':').unwrap_or(&protocol).to_owned()
    }

    /// `hostname`: None for an empty one.
    pub fn host(&self) -> Option<String> {
        Some(self.0.hostname()).filter(|h| !h.is_empty())
    }

    pub fn path(&self) -> String {
        self.0.pathname()
    }

    pub fn set_path(&mut self, path: &str) {
        self.0.set_pathname(path);
    }

    /// `search` without its '?'.
    pub fn query(&self) -> String {
        let search = self.0.search();
        search.strip_prefix('?').unwrap_or(&search).to_owned()
    }

    /// `query` is never empty here (an empty `search` would drop the `?`).
    pub fn set_query(&mut self, query: &str) {
        self.0.set_search(query);
    }

    pub fn href(&self) -> String {
        self.0.href()
    }
}

impl WebUrl {
    pub fn search_params(&self) -> Params {
        Params::parse(&self.query())
    }
}
