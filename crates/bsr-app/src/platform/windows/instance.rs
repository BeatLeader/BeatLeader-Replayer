use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND,
    ERROR_MORE_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_WRITE, HANDLE, HLOCAL,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
    TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_FIRST_PIPE_INSTANCE,
    FILE_SHARE_MODE, OPEN_EXISTING, PIPE_ACCESS_INBOUND,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    GetNamedPipeServerProcessId, WaitNamedPipeW, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_MESSAGE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::platform::forwarded_message::{decode, MAX_MESSAGE};
use crate::platform::{Claim, Incoming};

fn last_error() -> u32 {
    // SAFETY: reads the calling thread's last error
    unsafe { GetLastError() }.0
}

/// S-1-5-21-...
fn user_sid() -> Result<String, String> {
    // SAFETY: the process token queried for TokenUser into a buffer of the asked size; the SID's text freed after
    // copying
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return Err(format!("OpenProcessToken: {}", last_error()));
        }
        let mut len = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        let mut buffer = vec![0u64; (len as usize).div_ceil(8).max(1)];
        let queried = GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            (buffer.len() * 8) as u32,
            &mut len,
        );
        let query_error = last_error();
        let _ = CloseHandle(token);
        if queried.is_err() {
            return Err(format!("GetTokenInformation: {query_error}"));
        }
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        if ConvertSidToStringSidW(user.User.Sid, &mut text).is_err() {
            return Err(format!("ConvertSidToStringSidW: {}", last_error()));
        }
        let sid = String::from_utf16_lossy(text.as_wide());
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(sid)
    }
}

/// (the mutex's name, the pipe's name)
fn names(part: Option<&str>) -> Result<(String, String), String> {
    let sid = user_sid()?;
    let base = match part {
        Some(p) => format!("BeatLeaderReplays-{p}"),
        None => "BeatLeaderReplays".to_owned(),
    };
    Ok((
        format!("Local\\{base}-{sid}"),
        format!("\\\\.\\pipe\\{base}-{sid}"),
    ))
}

/// A per-user named mutex decides who runs; the running app serves a message-mode named pipe.
pub(crate) fn claim_instance(
    part: Option<&str>,
    messages: &[String],
    forward: bool,
    deliver: fn(Incoming),
) -> Claim {
    let (mutex, pipe) = match names(part) {
        Ok(n) => n,
        Err(e) => return Claim::Alone(e),
    };
    // SAFETY: a named mutex owned from here; its handle kept for the process' life (the system releases it when the
    // process ends, a crash included)
    let (created, error) = unsafe {
        let created = CreateMutexW(None, true, &HSTRING::from(mutex.as_str()));
        (created, GetLastError())
    };
    let handle = match created {
        Ok(h) => h,
        Err(_) => return Claim::Alone(format!("CreateMutexW: {}", error.0)),
    };
    if error != ERROR_ALREADY_EXISTS {
        return match serve(&pipe, deliver) {
            Ok(()) => Claim::Primary,
            Err(e) => Claim::Alone(e),
        };
    }
    // SAFETY: our handle of the other app's mutex, not needed
    unsafe {
        let _ = CloseHandle(handle);
    }
    if !forward {
        return Claim::Alone("another app runs; this launch's form is not forwarded".into());
    }
    let mut pid = None;
    for message in messages {
        match send(&pipe, message.as_bytes()) {
            Ok(p) => pid = Some(p),
            Err(e) => return Claim::Alone(format!("forwarding failed: {e}")),
        }
    }
    Claim::Forwarded(pid)
}

/// Waits up to 5 s for a starting app; returns its PID and lets it take the foreground.
fn send(pipe: &str, bytes: &[u8]) -> Result<u32, String> {
    let pipe_name = HSTRING::from(pipe);
    let deadline = Instant::now() + Duration::from_secs(5);
    // SAFETY: the pipe opened for writing, one WriteFile (one message), closed; the PIDs read into locals
    unsafe {
        let handle = loop {
            match CreateFileW(
                &pipe_name,
                GENERIC_WRITE.0,
                FILE_SHARE_MODE(0),
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            ) {
                Ok(h) => break h,
                Err(_) => {
                    let error = GetLastError();
                    if Instant::now() >= deadline
                        || !(error == ERROR_FILE_NOT_FOUND || error == ERROR_PIPE_BUSY)
                    {
                        return Err(format!("CreateFileW {pipe}: {}", error.0));
                    }
                    if error == ERROR_PIPE_BUSY {
                        let _ = WaitNamedPipeW(&pipe_name, 1000);
                    } else {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            }
        };
        let mut pid = 0u32;
        let _ = GetNamedPipeServerProcessId(handle, &mut pid);
        let mut written = 0u32;
        let wrote = WriteFile(handle, Some(bytes), Some(&mut written), None).is_ok();
        let error = last_error();
        if pid != 0 {
            let _ = AllowSetForegroundWindow(pid);
        }
        let _ = CloseHandle(handle);
        if !wrote || written as usize != bytes.len() {
            return Err(format!("WriteFile: {error}"));
        }
        Ok(pid)
    }
}

/// The first pipe instance (no other process may hold the name), local clients only, this user alone.
fn serve(pipe: &str, deliver: fn(Incoming)) -> Result<(), String> {
    let sid = user_sid()?;
    let only_this_user = HSTRING::from(format!("D:P(A;;GA;;;{sid})"));
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the descriptor made from the SDDL text; kept for the process' life (the pipe's attributes)
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &only_this_user,
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
    }
    .is_err()
    {
        return Err(format!("the pipe's security descriptor: {}", last_error()));
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    // SAFETY: the name and the attributes live through the call
    let handle = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(pipe),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            MAX_MESSAGE as u32 + 1,
            0,
            Some(&attributes),
        )
    };
    if handle.is_invalid() {
        return Err(format!("CreateNamedPipeW {pipe}: {}", last_error()));
    }
    let handle_value = handle.0 as usize;
    std::thread::Builder::new()
        .name("instance pipe".into())
        .spawn(move || receive_forever(HANDLE(handle_value as *mut c_void), deliver))
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn receive_forever(pipe: HANDLE, deliver: fn(Incoming)) {
    let mut buffer = vec![0u8; MAX_MESSAGE + 1];
    loop {
        // SAFETY: this thread's pipe handle for the process' life; reads into the buffer's length
        unsafe {
            if ConnectNamedPipe(pipe, None).is_err() && GetLastError() != ERROR_PIPE_CONNECTED {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            let mut pid = 0u32;
            let _ = GetNamedPipeClientProcessId(pipe, &mut pid);
            let mut read = 0u32;
            let received =
                ReadFile(pipe, Some(buffer.as_mut_slice()), Some(&mut read), None).is_ok();
            let error = GetLastError();
            let _ = DisconnectNamedPipe(pipe);
            let request = if !received && error == ERROR_MORE_DATA {
                Err(format!("a message over {MAX_MESSAGE} bytes"))
            } else if !received {
                Err(format!("ReadFile: {}", error.0))
            } else {
                decode(&buffer[..read as usize])
            };
            match request {
                Ok(request) => deliver(Incoming {
                    request,
                    from_pid: (pid != 0).then_some(pid),
                    via: "pipe",
                }),
                Err(why) => println!(
                    "{}",
                    serde_json::json!({"event": "forwardRefused", "via": "pipe", "fromPid": pid, "reason": why})
                ),
            }
        }
    }
}
