//! Knit's sign-in option for the Windows lock screen (ADR-060): a credential provider that is
//! invisible until klink hands it a password over a named pipe, then signs the locked user in with it.
//!
//! LogonUI loads this as SYSTEM while the screen is locked. A panic here would take the lock screen
//! down with it, so nothing in this crate may panic: no `unwrap`, no indexing, no arithmetic that can
//! overflow. It keeps no password: one is held from the pipe until Windows takes it, then wiped.

#![cfg(windows)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod pipe;
mod provider;
mod sign_in;

use std::ffi::c_void;

use klink_win::unlock::CLSID;
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_NOINTERFACE, E_POINTER, S_FALSE,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::UI::Shell::ICredentialProvider;
use windows::core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, object: *mut *mut c_void) -> Result<()> {
        if iid.is_null() || object.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: checked above; COM passes a place for one pointer.
        unsafe { *object = std::ptr::null_mut() };
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let provider: ICredentialProvider = provider::Provider::default().into();
        // SAFETY: as above.
        unsafe { provider.query(iid, object) }.ok()
    }
    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// # Safety
/// Called by COM with valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    iid: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    if class.is_null() || iid.is_null() || object.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked above.
    unsafe {
        *object = std::ptr::null_mut();
        if *class != CLSID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IClassFactory = Factory.into();
        if factory.query(iid, object).is_err() { E_NOINTERFACE } else { HRESULT(0) }
    }
}

/// Never while LogonUI runs: the pipe's thread may still be in this code.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}
