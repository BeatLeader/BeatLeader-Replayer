use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_MAX_CREDENTIAL_BLOB_SIZE,
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
};

const TARGET: &str = "Beat Saber Replayer/login";
const TARGET_WIDE: PCWSTR = w!("Beat Saber Replayer/login");
const USER_NAME: &str = "BeatLeader";

fn not_found(e: &windows::core::Error) -> bool {
    e.code() == ERROR_NOT_FOUND.to_hresult()
}

pub(crate) fn load_login_secret() -> Result<Option<String>, String> {
    let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: CredReadW fills `credential` with a buffer CredFree releases; the blob is copied before that
    let read = unsafe { CredReadW(TARGET_WIDE, CRED_TYPE_GENERIC, None, &mut credential) };
    match read {
        Ok(()) => {
            // SAFETY: on success `credential` points at a CREDENTIALW whose blob has CredentialBlobSize bytes
            let blob = unsafe {
                let c = &*credential;
                let blob = if c.CredentialBlob.is_null() {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize)
                        .to_vec()
                };
                CredFree(credential as *const std::ffi::c_void);
                blob
            };
            String::from_utf8(blob)
                .map(Some)
                .map_err(|_| "the stored login is no text".to_owned())
        }
        Err(e) if not_found(&e) => Ok(None),
        Err(e) => Err(format!("Credential Manager: {e}")),
    }
}

pub(crate) fn save_login_secret(secret: &str) -> Result<(), String> {
    if secret.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
        return Err("the login is too long for Credential Manager".into());
    }
    let mut target: Vec<u16> = TARGET.encode_utf16().chain([0]).collect();
    let mut user_name: Vec<u16> = USER_NAME.encode_utf16().chain([0]).collect();
    let mut blob = secret.as_bytes().to_vec();
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_mut_ptr()),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: PWSTR(user_name.as_mut_ptr()),
        ..Default::default()
    };
    // SAFETY: every pointer in `credential` points into a buffer that outlives the call
    unsafe { CredWriteW(&credential, 0) }.map_err(|e| format!("Credential Manager: {e}"))
}

pub(crate) fn delete_login_secret() -> Result<(), String> {
    // SAFETY: a NUL-terminated target name
    match unsafe { CredDeleteW(TARGET_WIDE, CRED_TYPE_GENERIC, None) } {
        Ok(()) => Ok(()),
        Err(e) if not_found(&e) => Ok(()),
        Err(e) => Err(format!("Credential Manager: {e}")),
    }
}
