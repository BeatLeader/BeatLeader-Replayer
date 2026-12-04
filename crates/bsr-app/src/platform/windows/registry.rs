use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW, RegEnumKeyExW,
    RegGetValueW, RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_CREATED_NEW_KEY, REG_CREATE_KEY_DISPOSITION,
    REG_EXPAND_SZ, REG_NONE, REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE,
    RRF_RT_REG_SZ,
};

pub(super) use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

pub(super) const READ: REG_SAM_FLAGS = KEY_READ;
pub(super) const READ_WRITE: REG_SAM_FLAGS = REG_SAM_FLAGS(KEY_READ.0 | KEY_WRITE.0);

/// A key's or value's name; the empty name is the key's (Default) value.
struct Name(HSTRING);

impl Name {
    fn new(name: &str) -> Name {
        Name(HSTRING::from(name))
    }

    fn pointer(&self) -> PCWSTR {
        if self.0.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(self.0.as_ptr())
        }
    }
}

fn wide_with_nul(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn succeeded(result: WIN32_ERROR) -> bool {
    result == ERROR_SUCCESS
}

/// An open key, closed on drop.
pub(super) struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: a key this process opened
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

impl Key {
    pub(super) fn open(root: HKEY, path: &str, access: REG_SAM_FLAGS) -> Option<Key> {
        let mut key = HKEY::default();
        // SAFETY: the path lives through the call; the handle written on success
        let result = unsafe { RegOpenKeyExW(root, &HSTRING::from(path), None, access, &mut key) };
        succeeded(result).then_some(Key(key))
    }

    pub(super) fn open_user(path: &str, access: REG_SAM_FLAGS) -> Option<Key> {
        Key::open(HKEY_CURRENT_USER, path, access)
    }

    pub(super) fn open_child(&self, path: &str, access: REG_SAM_FLAGS) -> Option<Key> {
        Key::open(self.0, path, access)
    }

    /// Made or opened under HKEY_CURRENT_USER; true when it was made now.
    pub(super) fn create_user(path: &str) -> Result<(Key, bool), String> {
        let mut key = HKEY::default();
        let mut disposition = REG_CREATE_KEY_DISPOSITION::default();
        // SAFETY: the path lives through the call; the handle and the disposition written on success
        let result = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &HSTRING::from(path),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                READ_WRITE,
                None,
                &mut key,
                Some(&mut disposition),
            )
        };
        if !succeeded(result) {
            return Err(format!("HKCU\\{path}: error {}", result.0));
        }
        Ok((Key(key), disposition == REG_CREATED_NEW_KEY))
    }

    fn set_value(
        &self,
        name: &str,
        kind: REG_VALUE_TYPE,
        data: Option<&[u8]>,
    ) -> Result<(), String> {
        let value_name = Name::new(name);
        // SAFETY: the name and the data live through the call
        let result = unsafe { RegSetValueExW(self.0, value_name.pointer(), None, kind, data) };
        if succeeded(result) {
            Ok(())
        } else {
            Err(format!("{name}: error {}", result.0))
        }
    }

    pub(super) fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.set_value(name, REG_SZ, Some(&wide_with_nul(value)))
    }

    pub(super) fn set_none(&self, name: &str) -> Result<(), String> {
        let value_name = Name::new(name);
        // SAFETY: the name lives through the call; no data
        let result =
            unsafe { RegSetValueExW(self.0, PCWSTR(value_name.0.as_ptr()), None, REG_NONE, None) };
        if succeeded(result) {
            Ok(())
        } else {
            Err(format!("{name}: error {}", result.0))
        }
    }

    /// A text value's text, "" for a value of another type; None when absent.
    pub(super) fn get(&self, name: &str) -> Option<String> {
        let value_name = Name::new(name);
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        // SAFETY: the size asked first, then the value read into a buffer of that size
        unsafe {
            if !succeeded(RegQueryValueExW(
                self.0,
                value_name.pointer(),
                None,
                Some(&mut kind),
                None,
                Some(&mut size),
            )) {
                return None;
            }
            let mut buffer = vec![0u16; (size as usize).div_ceil(2) + 1];
            let mut read = (buffer.len() * 2) as u32;
            if !succeeded(RegQueryValueExW(
                self.0,
                value_name.pointer(),
                None,
                Some(&mut kind),
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut read),
            )) {
                return None;
            }
            if kind != REG_SZ && kind != REG_EXPAND_SZ {
                return Some(String::new());
            }
            let chars = (read as usize / 2).min(buffer.len());
            Some(
                String::from_utf16_lossy(&buffer[..chars])
                    .trim_end_matches('\0')
                    .to_owned(),
            )
        }
    }

    pub(super) fn delete_value(&self, name: &str) -> bool {
        let value_name = Name::new(name);
        // SAFETY: the name lives through the call
        succeeded(unsafe { RegDeleteValueW(self.0, value_name.pointer()) })
    }

    /// (subkeys, values)
    pub(super) fn counts(&self) -> (u32, u32) {
        let (mut subkeys, mut values) = (0u32, 0u32);
        // SAFETY: only the two counts asked
        unsafe {
            let _ = RegQueryInfoKeyW(
                self.0,
                None,
                None,
                None,
                Some(&mut subkeys),
                None,
                None,
                Some(&mut values),
                None,
                None,
                None,
                None,
            );
        }
        (subkeys, values)
    }

    pub(super) fn subkey_names(&self) -> Vec<String> {
        const MAX_KEY_NAME: usize = 255;
        let mut names = Vec::new();
        let mut buffer = [0u16; MAX_KEY_NAME + 1];
        for index in 0.. {
            let mut len = buffer.len() as u32;
            // SAFETY: the buffer's length in characters passed; the name written without its NUL
            let result = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    Some(PWSTR(buffer.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if !succeeded(result) {
                break;
            }
            names.push(String::from_utf16_lossy(
                &buffer[..(len as usize).min(buffer.len())],
            ));
        }
        names
    }
}

/// The key and everything under it, from HKEY_CURRENT_USER.
pub(super) fn delete_user_tree(path: &str) -> bool {
    let wide_path = HSTRING::from(path);
    // SAFETY: the path lives through the calls; RegDeleteTreeW with a subkey deletes the key itself too, RegDeleteKeyW
    // only runs when it is still there
    unsafe {
        succeeded(RegDeleteTreeW(HKEY_CURRENT_USER, &wide_path))
            && (Key::open_user(path, READ).is_none()
                || succeeded(RegDeleteKeyW(HKEY_CURRENT_USER, &wide_path)))
    }
}

/// A key without subkeys, from HKEY_CURRENT_USER.
pub(super) fn delete_user_key(path: &str) -> bool {
    // SAFETY: the path lives through the call
    succeeded(unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(path)) })
}

/// A text value under HKEY_CURRENT_USER.
pub(super) fn user_text(subkey: &str, value: &str) -> Option<String> {
    let mut buffer = vec![0u16; 1024];
    let mut bytes = (buffer.len() * 2) as u32;
    // SAFETY: the buffer's size in bytes passed; the value NUL-terminated by the call
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(subkey),
            &HSTRING::from(value),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if !succeeded(result) {
        return None;
    }
    let chars = (bytes as usize / 2).min(buffer.len());
    Some(
        String::from_utf16_lossy(&buffer[..chars])
            .trim_end_matches('\0')
            .to_owned(),
    )
}
