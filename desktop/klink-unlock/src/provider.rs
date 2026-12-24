//! The COM objects LogonUI talks to.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL, E_POINTER, NTSTATUS};
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::System::Com::CoTaskMemAlloc;
use windows::Win32::UI::Shell::{
    CPFIS_NONE, CPFS_DISPLAY_IN_SELECTED_TILE, CPFT_LARGE_TEXT, CPGSR_NO_CREDENTIAL_NOT_FINISHED,
    CPGSR_RETURN_CREDENTIAL_FINISHED, CPSI_NONE, CPUS_LOGON, CPUS_UNLOCK_WORKSTATION,
    CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION, CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR,
    CREDENTIAL_PROVIDER_FIELD_INTERACTIVE_STATE, CREDENTIAL_PROVIDER_FIELD_STATE,
    CREDENTIAL_PROVIDER_GET_SERIALIZATION_RESPONSE, CREDENTIAL_PROVIDER_NO_DEFAULT,
    CREDENTIAL_PROVIDER_STATUS_ICON, CREDENTIAL_PROVIDER_USAGE_SCENARIO, ICredentialProvider,
    ICredentialProvider_Impl, ICredentialProviderCredential, ICredentialProviderCredential_Impl,
    ICredentialProviderCredential2, ICredentialProviderCredential2_Impl, ICredentialProviderCredentialEvents,
    ICredentialProviderEvents, ICredentialProviderSetUserArray, ICredentialProviderSetUserArray_Impl,
    ICredentialProviderUserArray,
};
use windows::core::{BOOL, GUID, PCWSTR, PWSTR, Ref, Result, implement};

use crate::sign_in::{Secret, User, co_string};

const LABEL: &str = "Knit: unlocking from your phone";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// LogonUI's callback. Microsoft's own sample calls it from a second thread as it is, too.
#[derive(Clone)]
struct Events(ICredentialProviderEvents, usize);
// SAFETY: see above; the reference count is atomic.
unsafe impl Send for Events {}

/// What the pipe's thread and LogonUI's thread share, from Advise to UnAdvise.
#[derive(Default)]
pub struct Shared {
    pub stop: AtomicBool,
    events: Mutex<Option<Events>>,
    /// The password waiting to be used, and where Windows' verdict on it goes.
    waiting: Mutex<Option<Secret>>,
    verdict: Mutex<Option<Sender<i32>>>,
}

impl Shared {
    fn changed(&self) {
        // Cloned out first: LogonUI may call back into this provider from inside.
        let events = lock(&self.events).clone();
        if let Some(Events(events, context)) = events {
            // SAFETY: a live reference to LogonUI's own object.
            let _ = unsafe { events.CredentialsChanged(context) };
        }
    }

    /// Offers the password to LogonUI, which signs in with it at once.
    pub fn offer(&self, secret: Secret) -> Receiver<i32> {
        let (tx, rx) = channel();
        *lock(&self.verdict) = Some(tx);
        *lock(&self.waiting) = Some(secret);
        self.changed();
        rx
    }

    /// Takes the offer back, used or not: Knit is off the lock screen again.
    pub fn withdraw(&self) {
        *lock(&self.verdict) = None;
        *lock(&self.waiting) = None;
        self.changed();
    }

    fn judged(&self, status: i32) {
        if let Some(tx) = lock(&self.verdict).take() {
            let _ = tx.send(status);
        }
    }
}

#[derive(Default)]
struct State {
    scenario: CREDENTIAL_PROVIDER_USAGE_SCENARIO,
    users: Option<ICredentialProviderUserArray>,
    user: Option<Arc<User>>,
    shared: Option<Arc<Shared>>,
}

#[implement(ICredentialProvider, ICredentialProviderSetUserArray)]
#[derive(Default)]
pub struct Provider {
    state: Mutex<State>,
}

impl ICredentialProvider_Impl for Provider_Impl {
    fn SetUsageScenario(&self, scenario: CREDENTIAL_PROVIDER_USAGE_SCENARIO, _flags: u32) -> Result<()> {
        // Unlocking comes as either of the two since Windows 10. Nothing else is Knit's business.
        if scenario != CPUS_LOGON && scenario != CPUS_UNLOCK_WORKSTATION {
            return Err(E_NOTIMPL.into());
        }
        lock(&self.state).scenario = scenario;
        Ok(())
    }

    fn SetSerialization(&self, _: *const CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Advise(&self, events: Ref<ICredentialProviderEvents>, context: usize) -> Result<()> {
        self.UnAdvise()?;
        let mut state = lock(&self.state);
        // Nobody signed in here (after a restart, say): there is nothing to unlock.
        let Some(session) = klink_win::unlock::session() else { return Ok(()) };
        let Some(user) = User::of_session(session, state.users.as_ref()) else { return Ok(()) };
        let shared = Arc::new(Shared::default());
        *lock(&shared.events) = events.cloned().map(|e| Events(e, context));
        let (user, sid) = (Arc::new(user), shared.clone());
        let for_pipe = user.sid.clone();
        let started = std::thread::Builder::new()
            .name("knit-unlock".into())
            .spawn(move || crate::pipe::serve(&sid, session, &for_pipe));
        if started.is_ok() {
            state.user = Some(user);
            state.shared = Some(shared);
        }
        Ok(())
    }

    fn UnAdvise(&self) -> Result<()> {
        // The thread is not waited for: it may be calling LogonUI, which is here.
        if let Some(shared) = lock(&self.state).shared.take() {
            shared.stop.store(true, Ordering::Relaxed);
            *lock(&shared.events) = None;
            *lock(&shared.waiting) = None;
        }
        Ok(())
    }

    fn GetFieldDescriptorCount(&self) -> Result<u32> {
        Ok(1)
    }

    fn GetFieldDescriptorAt(&self, index: u32) -> Result<*mut CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR> {
        if index != 0 {
            return Err(E_INVALIDARG.into());
        }
        let label = co_string(LABEL)?;
        // SAFETY: a new block of the right size, written before it is handed over; LogonUI frees it.
        unsafe {
            let p = CoTaskMemAlloc(size_of::<CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR>())
                .cast::<CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR>();
            if p.is_null() {
                return Err(windows::Win32::Foundation::E_OUTOFMEMORY.into());
            }
            p.write(CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR {
                dwFieldID: 0,
                cpft: CPFT_LARGE_TEXT,
                pszLabel: label,
                guidFieldType: GUID::zeroed(),
            });
            Ok(p)
        }
    }

    /// Nothing to show, until a password waits: then that one, to be used at once.
    fn GetCredentialCount(&self, count: *mut u32, default: *mut u32, auto: *mut BOOL) -> Result<()> {
        if count.is_null() || default.is_null() || auto.is_null() {
            return Err(E_POINTER.into());
        }
        let state = lock(&self.state);
        let waiting = state.shared.as_ref().is_some_and(|s| lock(&s.waiting).is_some());
        // SAFETY: checked above.
        unsafe {
            *count = waiting.into();
            *default = if waiting { 0 } else { CREDENTIAL_PROVIDER_NO_DEFAULT };
            *auto = waiting.into();
        }
        Ok(())
    }

    fn GetCredentialAt(&self, index: u32) -> Result<ICredentialProviderCredential> {
        let state = lock(&self.state);
        let (0, Some(user), Some(shared)) = (index, &state.user, &state.shared) else {
            return Err(E_INVALIDARG.into());
        };
        let credential: ICredentialProviderCredential2 =
            Credential { scenario: state.scenario, user: user.clone(), shared: shared.clone() }.into();
        Ok(credential.into())
    }
}

impl ICredentialProviderSetUserArray_Impl for Provider_Impl {
    fn SetUserArray(&self, users: Ref<ICredentialProviderUserArray>) -> Result<()> {
        lock(&self.state).users = users.cloned();
        Ok(())
    }
}

#[implement(ICredentialProviderCredential2)]
struct Credential {
    scenario: CREDENTIAL_PROVIDER_USAGE_SCENARIO,
    user: Arc<User>,
    shared: Arc<Shared>,
}

impl ICredentialProviderCredential_Impl for Credential_Impl {
    fn Advise(&self, _: Ref<ICredentialProviderCredentialEvents>) -> Result<()> {
        Ok(())
    }
    fn UnAdvise(&self) -> Result<()> {
        Ok(())
    }
    /// Whether to sign in as soon as it is selected.
    fn SetSelected(&self) -> Result<BOOL> {
        Ok(lock(&self.shared.waiting).is_some().into())
    }
    fn SetDeselected(&self) -> Result<()> {
        Ok(())
    }
    fn GetFieldState(
        &self,
        field: u32,
        state: *mut CREDENTIAL_PROVIDER_FIELD_STATE,
        interactive: *mut CREDENTIAL_PROVIDER_FIELD_INTERACTIVE_STATE,
    ) -> Result<()> {
        if field != 0 {
            return Err(E_INVALIDARG.into());
        }
        if state.is_null() || interactive.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: checked above.
        unsafe {
            *state = CPFS_DISPLAY_IN_SELECTED_TILE;
            *interactive = CPFIS_NONE;
        }
        Ok(())
    }
    fn GetStringValue(&self, field: u32) -> Result<PWSTR> {
        if field == 0 { co_string(LABEL) } else { Err(E_INVALIDARG.into()) }
    }

    /// The password, packed the way Windows wants it. It can be had once.
    fn GetSerialization(
        &self,
        response: *mut CREDENTIAL_PROVIDER_GET_SERIALIZATION_RESPONSE,
        packed: *mut CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION,
        text: *mut PWSTR,
        icon: *mut CREDENTIAL_PROVIDER_STATUS_ICON,
    ) -> Result<()> {
        if response.is_null() || packed.is_null() || text.is_null() || icon.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: checked above.
        unsafe {
            *response = CPGSR_NO_CREDENTIAL_NOT_FINISHED;
            *packed = CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION::default();
            *text = PWSTR::null();
            *icon = CPSI_NONE;
        }
        let Some(secret) = lock(&self.shared.waiting).take() else { return Ok(()) };
        match crate::sign_in::pack(&self.user, &secret, self.scenario) {
            Ok(p) => {
                // SAFETY: checked above.
                unsafe {
                    *packed = p;
                    *response = CPGSR_RETURN_CREDENTIAL_FINISHED;
                }
                Ok(())
            }
            Err(e) => {
                self.shared.judged(e.code().0);
                Err(e)
            }
        }
    }

    fn ReportResult(
        &self,
        status: NTSTATUS,
        _substatus: NTSTATUS,
        text: *mut PWSTR,
        icon: *mut CREDENTIAL_PROVIDER_STATUS_ICON,
    ) -> Result<()> {
        // Windows' own words for what went wrong.
        if !text.is_null() && !icon.is_null() {
            // SAFETY: checked above.
            unsafe {
                *text = PWSTR::null();
                *icon = CPSI_NONE;
            }
        }
        self.shared.judged(status.0);
        Ok(())
    }

    fn GetBitmapValue(&self, _: u32) -> Result<HBITMAP> {
        Err(E_NOTIMPL.into())
    }
    fn GetCheckboxValue(&self, _: u32, _: *mut BOOL, _: *mut PWSTR) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetSubmitButtonValue(&self, _: u32) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }
    fn GetComboBoxValueCount(&self, _: u32, _: *mut u32, _: *mut u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetComboBoxValueAt(&self, _: u32, _: u32) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }
    fn SetStringValue(&self, _: u32, _: &PCWSTR) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn SetCheckboxValue(&self, _: u32, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn SetComboBoxSelectedValue(&self, _: u32, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn CommandLinkClicked(&self, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl ICredentialProviderCredential2_Impl for Credential_Impl {
    /// Shown under the locked user, not as a tile of its own.
    fn GetUserSid(&self) -> Result<PWSTR> {
        co_string(&self.user.sid)
    }
}
