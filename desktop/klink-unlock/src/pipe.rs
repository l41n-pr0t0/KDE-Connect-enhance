//! The pipe klink hands the password over: open to SYSTEM and the locked session's user only.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use klink_win::unlock::{MAX_PASSWORD, PIPE_ACCESS, pipe_name, wipe};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_MESSAGE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_RETURN,
};
use windows::core::{Error, HSTRING, Result};

use crate::provider::Shared;
use crate::sign_in::Secret;

const TICK_MS: u32 = 100;
/// How long klink gets to send the password once connected.
const SEND_WITHIN: Duration = Duration::from_secs(5);
/// How long Windows gets to judge it (a domain controller may be slow).
const JUDGED_WITHIN: Duration = Duration::from_secs(20);

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: this type owns its handle.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct Pipe {
    pipe: Handle,
    event: Handle,
}

impl Pipe {
    fn new(session: u32, user_sid: &str) -> Result<Pipe> {
        let sddl = HSTRING::from(format!("O:SYG:SYD:P(A;;GA;;;SY)(A;;0x{PIPE_ACCESS:x};;;{user_sid})"));
        let name = HSTRING::from(pipe_name(session));
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the strings and the descriptor outlive the calls that use them; it is freed once.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut sd, None)?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: false.into(),
            };
            // The first and only instance: a pipe of this name made by anyone else fails the call.
            let pipe = CreateNamedPipeW(
                &name,
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64,
                MAX_PASSWORD as u32,
                0,
                Some(&attributes),
            );
            let failed = pipe.is_invalid().then(Error::from_thread);
            let _ = LocalFree(Some(HLOCAL(sd.0)));
            if let Some(e) = failed {
                return Err(e);
            }
            Ok(Pipe { pipe: Handle(pipe), event: Handle(CreateEventW(None, true, false, None)?) })
        }
    }

    /// Runs one overlapped call to its end, or cancels it when `stop` says so. Returns the number
    /// of bytes moved.
    fn run(&self, start: impl FnOnce(*mut OVERLAPPED) -> Result<()>, stop: impl Fn() -> bool) -> Option<usize> {
        let mut o = OVERLAPPED { hEvent: self.event.0, ..Default::default() };
        let mut n = 0;
        match start(&mut o) {
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => return Some(0),
            Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => return None,
            _ => {}
        }
        // SAFETY: `o` stays in place until the call has ended: waited for here on every path.
        unsafe {
            while WaitForSingleObject(self.event.0, TICK_MS) != WAIT_OBJECT_0 {
                if stop() {
                    let _ = CancelIoEx(self.pipe.0, Some(&o));
                    let _ = GetOverlappedResult(self.pipe.0, &o, &mut n, true);
                    return None;
                }
            }
            GetOverlappedResult(self.pipe.0, &o, &mut n, true).ok()?;
        }
        Some(n as usize)
    }
}

/// Serves the pipe until `shared` is stopped: one password at a time, each used once.
pub fn serve(shared: &Arc<Shared>, session: u32, user_sid: &str) {
    let stopped = || shared.stop.load(Ordering::Relaxed);
    // The one before may still be closing its pipe.
    let pipe = loop {
        match Pipe::new(session, user_sid) {
            Ok(p) => break p,
            Err(_) if stopped() => return,
            Err(_) => std::thread::sleep(Duration::from_millis(u64::from(TICK_MS))),
        }
    };
    while !stopped() {
        // SAFETY: the pipe is open; the OVERLAPPED is `run`'s.
        if pipe.run(|o| unsafe { ConnectNamedPipe(pipe.pipe.0, Some(o)) }, stopped).is_some() {
            one(&pipe, shared);
        }
        // SAFETY: the pipe is open.
        let _ = unsafe { DisconnectNamedPipe(pipe.pipe.0) };
    }
}

fn one(pipe: &Pipe, shared: &Arc<Shared>) {
    let stopped = || shared.stop.load(Ordering::Relaxed);
    let started = Instant::now();
    let mut buffer = vec![0u8; MAX_PASSWORD];
    let read = pipe.run(
        // SAFETY: `buffer` outlives `run`, which waits for the call to end.
        |o| unsafe { ReadFile(pipe.pipe.0, Some(&mut buffer), None, Some(o)) },
        || stopped() || started.elapsed() > SEND_WITHIN,
    );
    let secret = read.and_then(|n| buffer.get(..n)).and_then(Secret::new);
    wipe(&mut buffer);
    let Some(secret) = secret else { return };

    let verdict = shared.offer(secret);
    let asked = Instant::now();
    let status = loop {
        match verdict.recv_timeout(Duration::from_millis(u64::from(TICK_MS))) {
            Ok(status) => break Some(status),
            Err(RecvTimeoutError::Timeout) if !stopped() && asked.elapsed() < JUDGED_WITHIN => {}
            Err(_) => break None,
        }
    };
    if let Some(status) = status {
        let answer = status.to_le_bytes();
        // SAFETY: `answer` outlives `run`.
        let _ = pipe.run(
            |o| unsafe { WriteFile(pipe.pipe.0, Some(&answer), None, Some(o)) },
            || stopped() || asked.elapsed() > JUDGED_WITHIN + SEND_WITHIN,
        );
        // Otherwise disconnecting drops what klink has not read yet.
        // SAFETY: the pipe is open.
        let _ = unsafe { FlushFileBuffers(pipe.pipe.0) };
        if status < 0 && !stopped() {
            close_message();
        }
    }
    shared.withdraw();
}

/// Presses Enter: LogonUI says that the password was wrong with an OK button, and takes no other
/// password until someone at the computer has pressed it.
fn close_message() {
    // It fades in.
    std::thread::sleep(Duration::from_millis(700));
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_RETURN, dwFlags: flags, ..Default::default() } },
    };
    // SAFETY: two whole INPUTs of the size given.
    unsafe { SendInput(&[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32) };
}
