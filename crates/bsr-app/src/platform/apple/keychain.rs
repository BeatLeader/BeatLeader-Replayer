use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};

const SERVICE: &str = "com.beatleader.replay.login";
const ACCOUNT: &str = "BeatLeader";
/// errSecItemNotFound
const ITEM_NOT_FOUND: i32 = -25300;

pub(crate) fn load_login_secret() -> Result<Option<String>, String> {
    match get_generic_password(SERVICE, ACCOUNT) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| "the stored login is no text".to_owned()),
        Err(e) if e.code() == ITEM_NOT_FOUND => Ok(None),
        Err(e) => Err(format!("the Keychain: {e}")),
    }
}

pub(crate) fn save_login_secret(secret: &str) -> Result<(), String> {
    set_generic_password(SERVICE, ACCOUNT, secret.as_bytes())
        .map_err(|e| format!("the Keychain: {e}"))
}

pub(crate) fn delete_login_secret() -> Result<(), String> {
    match delete_generic_password(SERVICE, ACCOUNT) {
        Err(e) if e.code() != ITEM_NOT_FOUND => Err(format!("the Keychain: {e}")),
        _ => Ok(()),
    }
}
