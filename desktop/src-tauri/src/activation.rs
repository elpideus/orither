//! A click on one of Orither's toasts, as Windows brings it through COM: from the Action Center,
//! where a toast's own events are no longer heard, and from a toast left by an Orither that was
//! closed, which Windows then starts. Registered for this user alone, with no administrator, and
//! taken away by the uninstaller (windows/hooks.nsh).

use std::{ffi::c_void, path::Path};

use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::CLASS_E_NOAGGREGATION,
        System::Com::{CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoInitializeEx, CoRegisterClassObject, IClassFactory, IClassFactory_Impl, REGCLS_MULTIPLEUSE},
        UI::Notifications::{INotificationActivationCallback, INotificationActivationCallback_Impl, NOTIFICATION_USER_INPUT_DATA},
    },
    core::{BOOL, GUID, IUnknown, Interface, PCWSTR, Ref, implement},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

/// Orither's COM class, as the registry and the uninstaller name it.
const CLASS: GUID = GUID::from_u128(0x58c461d2_c2cd_4bde_b4e1_5842f14ba450);

/// What a click says: what the toast was launched with.
type Clicked = Box<dyn Fn(String) + Send + Sync>;

#[implement(INotificationActivationCallback)]
struct Activator(Clicked);

impl INotificationActivationCallback_Impl for Activator_Impl {
    // What was typed into a toast comes here too: Orither's toasts have no place to type yet.
    fn Activate(&self, _app: &PCWSTR, launched: &PCWSTR, _typed: *const NOTIFICATION_USER_INPUT_DATA, _count: u32) -> windows::core::Result<()> {
        // SAFETY: Windows hands over a text ended by a zero.
        let launched = unsafe { launched.to_string() }.unwrap_or_default();
        (self.0)(launched);
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Factory(INotificationActivationCallback);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, wanted: *const GUID, object: *mut *mut c_void) -> windows::core::Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        // SAFETY: the pointers COM gave for the interface it asks for and where to put it.
        unsafe { self.0.query(wanted, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Has Windows bring this program the clicks on the toasts of `app_id`, on COM's own threads.
/// The thread that calls this must stay for as long as Orither runs.
pub fn listen(app_id: &str, icon: Option<&Path>, clicked: impl Fn(String) + Send + Sync + 'static) -> Result<()> {
    register(app_id, icon).context("registering for clicks on notifications")?;
    // SAFETY: COM's own calls, with a factory that the registration keeps.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let factory: IClassFactory = Factory(Activator(Box::new(clicked)).into()).into();
        CoRegisterClassObject(&CLASS, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE)?;
    }
    Ok(())
}

/// The class as the registry writes it, `{58C461D2-...}`.
fn class_name() -> String {
    format!("{{{CLASS:?}}}")
}

/// Names the class for the toasts' app id, and the program that answers for it: this one, started
/// in the background if it does not run.
fn register(app_id: &str, icon: Option<&Path>) -> Result<()> {
    let program = std::env::current_exe()?;
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let class = class_name();
    let (server, _) = user.create_subkey(format!(r"Software\Classes\CLSID\{class}\LocalServer32"))?;
    server.set_value("", &format!("\"{}\" {}", program.display(), crate::BACKGROUND))?;
    let (app, _) = user.create_subkey(format!(r"Software\Classes\AppUserModelId\{app_id}"))?;
    app.set_value("DisplayName", &"Orither")?;
    if let Some(icon) = icon {
        app.set_value("IconUri", &icon.as_os_str())?;
    }
    app.set_value("CustomActivator", &class)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_uninstaller_takes_away_the_class_that_is_registered() {
        let hooks = include_str!("../windows/hooks.nsh");
        assert!(hooks.contains(&format!(r"Software\Classes\CLSID\{}", class_name())), "{}", class_name());
    }
}
