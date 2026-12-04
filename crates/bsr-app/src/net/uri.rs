use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

/// What encodeURIComponent leaves as it is.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// encodeURIComponent.
pub(crate) fn encode_component(text: &str) -> String {
    utf8_percent_encode(text, COMPONENT).to_string()
}

/// A malformed escape stays as it is; a result that is no UTF-8 gives the text back.
pub(crate) fn decode_component(text: &str) -> String {
    percent_decode_str(text)
        .decode_utf8()
        .map_or_else(|_| text.to_owned(), |decoded| decoded.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_as_encode_uri_component() {
        assert_eq!(encode_component("76561198 a/b"), "76561198%20a%2Fb");
        assert_eq!(encode_component("-_.!~*'()"), "-_.!~*'()");
        assert_eq!(encode_component("é+&="), "%C3%A9%2B%26%3D");
    }

    #[test]
    fn decodes_two_hex_digits_only() {
        assert_eq!(decode_component("my%20config.json"), "my config.json");
        assert_eq!(decode_component("%C3%A9"), "é");
        assert_eq!(decode_component("a%+5b"), "a%+5b");
        assert_eq!(decode_component("a%-5b"), "a%-5b");
        assert_eq!(decode_component("a%5"), "a%5");
        assert_eq!(decode_component("%zz"), "%zz");
        assert_eq!(decode_component("%FF"), "%FF");
    }
}
