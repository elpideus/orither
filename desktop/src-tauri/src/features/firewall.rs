//! Whether Windows Firewall keeps phones on the local network from reaching Orither, and the one
//! change that lets them in. Windows asks once, as Orither first listens: a "Cancel" there, or an
//! account without administrator rights whatever it answers, leaves rules that block Orither's
//! program for good, and Windows never asks again. A block beats an allow, so the fix turns those
//! off and allows Orither's program, UDP from the local network, with one administrator's
//! question. Elsewhere there is nothing to see.
//!
//! - `firewall/state` answers `{"supported", "blocked", "fixable"}`.
//! - `firewall/allow` asks for the administrator's rights and answers the state after.
//! - The notice `firewall/changed` says so when it changes.

use std::sync::Arc;

use anyhow::{Result, bail};
use async_trait::async_trait;
use serde::Serialize;
use serde_json::{Value, json};

use super::{Feature, Phone};

#[cfg(windows)]
use self::windows::read;
#[cfg(windows)]
pub use self::windows::allow_this_program;

/// Firewall profiles are bits: domain, private and public networks.
#[cfg(any(windows, test))]
const PROFILES: i32 = 7;

/// One of the firewall's rules, as far as it matters here.
#[cfg(any(windows, test))]
struct Rule {
    program: String,
    inbound: bool,
    blocks: bool,
    enabled: bool,
    /// Whether it covers UDP, which the link speaks.
    udp: bool,
    profiles: i32,
}

/// How the firewall treats the networks this computer is on.
#[cfg(any(windows, test))]
struct Networks {
    /// The profiles in use.
    current: i32,
    /// Those with the firewall on.
    on: i32,
    /// Those that block what no rule allows.
    blocks_by_default: i32,
    /// Those that block everything coming in, rules or not.
    blocks_all: i32,
}

/// What the UI is told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct State {
    /// Whether this system has a firewall Orither looks at.
    pub supported: bool,
    pub blocked: bool,
    /// Whether Orither's one change would let phones in.
    pub fixable: bool,
}

/// The two paths are of one file, as Windows writes them: in any case, and sometimes with `\\?\`.
#[cfg(any(windows, test))]
fn same_program(a: &str, b: &str) -> bool {
    let plain = |path: &str| path.strip_prefix(r"\\?\").unwrap_or(path).to_lowercase();
    plain(a) == plain(b)
}

#[cfg(any(windows, test))]
fn judge(program: &str, networks: &Networks, rules: impl IntoIterator<Item = Rule>) -> State {
    let state = |blocked, fixable| State { supported: true, blocked, fixable };
    let active = networks.current & networks.on & PROFILES;
    if active == 0 {
        return state(false, false);
    }
    if networks.blocks_all & active != 0 {
        return state(true, false);
    }
    let (mut refused, mut allowed) = (0, 0);
    for rule in rules {
        if rule.enabled && rule.inbound && rule.udp && same_program(&rule.program, program) {
            if rule.blocks {
                refused |= rule.profiles;
            } else {
                allowed |= rule.profiles;
            }
        }
    }
    // Without any rule, as before Windows' question is answered or with its notifications off,
    // what comes in is dropped.
    let blocked = refused & active != 0 || (networks.blocks_by_default & active != 0 && allowed & active == 0);
    state(blocked, blocked)
}

pub struct Firewall {
    #[cfg_attr(not(windows), allow(dead_code))]
    phone: Phone,
}

impl Firewall {
    pub fn new(phone: Phone) -> Arc<dyn Feature> {
        let firewall = Arc::new(Self { phone });
        #[cfg(windows)]
        tauri::async_runtime::spawn(firewall.clone().watch());
        firewall
    }

    /// Looks often just after Orither starts, when Windows' question may still be on screen, then
    /// now and then, and tells the UI when the answer changes.
    #[cfg(windows)]
    async fn watch(self: Arc<Self>) {
        use std::time::Duration;

        let mut told = State { supported: true, blocked: false, fixable: false };
        let mut waits = [5, 10, 15, 30, 60, 120].into_iter();
        loop {
            tokio::time::sleep(Duration::from_secs(waits.next().unwrap_or(600))).await;
            let Ok(now) = current().await else { continue };
            if now != told {
                if now.blocked {
                    tracing::warn!("Windows Firewall keeps phones on this network from reaching Orither");
                }
                told = now;
                self.phone.tell_ui("firewall", "changed", json!(now));
            }
        }
    }

    async fn allow(&self) -> Result<Value> {
        #[cfg(windows)]
        {
            use tauri::Manager;
            let window = self.phone.app.get_webview_window("main").and_then(|window| window.hwnd().ok()).map(|hwnd| hwnd.0 as isize);
            let asked = tauri::async_runtime::spawn_blocking(move || crate::elevation::ask(crate::elevation::ALLOW_NETWORK, window));
            if !asked.await?? {
                bail!("Windows did not make the change, as its question was answered No.");
            }
            let now = current().await?;
            self.phone.tell_ui("firewall", "changed", json!(now));
            if now.blocked {
                bail!("Windows still blocks Orither. Another firewall or a work policy may be in charge.");
            }
            Ok(json!(now))
        }
        #[cfg(not(windows))]
        bail!("There is no Windows Firewall on this computer.")
    }
}

/// How things stand, asked of Windows on a thread of its own.
#[cfg(windows)]
async fn current() -> Result<State> {
    tauri::async_runtime::spawn_blocking(read).await?
}

#[cfg(not(windows))]
async fn current() -> Result<State> {
    Ok(State::default())
}

#[async_trait]
impl Feature for Firewall {
    fn id(&self) -> &'static str {
        "firewall"
    }

    async fn command(&self, method: &str, _body: &Value) -> Option<Result<Value>> {
        Some(match method {
            "state" => current().await.map(|state| json!(state)),
            "allow" => self.allow().await,
            _ => return None,
        })
    }
}

#[cfg(windows)]
mod windows {
    use anyhow::{Context, Result};
    use windows::{
        Win32::{
            Foundation::{VARIANT_BOOL, VARIANT_TRUE},
            NetworkManagement::WindowsFirewall::{
                INetFwPolicy2, INetFwRule, INetFwRules, NET_FW_ACTION_ALLOW, NET_FW_ACTION_BLOCK, NET_FW_IP_PROTOCOL_ANY,
                NET_FW_IP_PROTOCOL_UDP, NET_FW_PROFILE2_ALL, NET_FW_PROFILE_TYPE2, NET_FW_RULE_DIR_IN, NetFwPolicy2, NetFwRule,
            },
            System::{
                Com::{
                    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
                    CoUninitialize, IDispatch,
                },
                Environment::ExpandEnvironmentStringsW,
                Ole::IEnumVARIANT,
                Variant::VARIANT,
            },
        },
        core::{BSTR, HSTRING, Interface},
    };

    use super::{Networks, Rule, State, judge, same_program};

    /// The name of Orither's own rule, and the group its rules are in.
    const NAME: &str = "Orither: phones on this network";
    const GROUP: &str = "Orither";

    /// Runs `work` with COM ready on this thread.
    fn with_com<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
        // SAFETY: COM stays ready until every object the work made is gone, as it is
        // when the work returns.
        unsafe {
            let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            let done = work();
            if ready.is_ok() {
                CoUninitialize();
            }
            done
        }
    }

    fn this_program() -> Result<String> {
        Ok(std::env::current_exe().context("finding Orither")?.to_string_lossy().into_owned())
    }

    fn policy() -> Result<INetFwPolicy2> {
        // SAFETY: a plain creation of Windows' own firewall object.
        unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER) }.context("asking Windows about its firewall")
    }

    /// Every rule the firewall has.
    fn each(rules: &INetFwRules, mut visit: impl FnMut(INetFwRule)) -> Result<()> {
        // SAFETY: the enumerator is Windows' own, and each value is dropped after use.
        unsafe {
            let listed: IEnumVARIANT = rules._NewEnum()?.cast()?;
            loop {
                let mut values = [VARIANT::default()];
                let mut got = 0;
                if listed.Next(&mut values, &mut got).is_err() || got == 0 {
                    return Ok(());
                }
                // The firewall hands each rule out as an IDispatch, which is not taken for
                // an IUnknown.
                let rule = IDispatch::try_from(&values[0]).and_then(|object| object.cast::<INetFwRule>());
                if let Ok(rule) = rule {
                    visit(rule);
                }
            }
        }
    }

    /// A rule's program, with the `%variables%` some rules are written with replaced.
    fn program_of(rule: &INetFwRule) -> Option<String> {
        // SAFETY: reads of one rule's properties.
        let written = unsafe { rule.ApplicationName() }.ok()?;
        if written.is_empty() {
            return None;
        }
        let written = written.to_string();
        if !written.contains('%') {
            return Some(written);
        }
        let mut buffer = [0u16; 1024];
        // SAFETY: writes at most the buffer's length.
        let used = unsafe { ExpandEnvironmentStringsW(&HSTRING::from(&written), Some(&mut buffer)) };
        let end = (used as usize).checked_sub(1).filter(|end| *end < buffer.len())?;
        Some(String::from_utf16_lossy(&buffer[..end]))
    }

    fn view(rule: &INetFwRule) -> Option<Rule> {
        let program = program_of(rule)?;
        // SAFETY: reads of one rule's properties.
        unsafe {
            let protocol = rule.Protocol().ok()?;
            Some(Rule {
                program,
                inbound: rule.Direction().ok()? == NET_FW_RULE_DIR_IN,
                blocks: rule.Action().ok()? == NET_FW_ACTION_BLOCK,
                enabled: rule.Enabled().ok()?.as_bool(),
                udp: protocol == NET_FW_IP_PROTOCOL_UDP.0 || protocol == NET_FW_IP_PROTOCOL_ANY.0,
                profiles: rule.Profiles().ok()?,
            })
        }
    }

    fn networks(policy: &INetFwPolicy2) -> Result<Networks> {
        // SAFETY: reads of the firewall's settings.
        unsafe {
            let current = policy.CurrentProfileTypes()?;
            let mut networks = Networks { current, on: 0, blocks_by_default: 0, blocks_all: 0 };
            for bit in [1, 2, 4] {
                let profile = NET_FW_PROFILE_TYPE2(bit);
                let set = |flag: VARIANT_BOOL| if flag.as_bool() { bit } else { 0 };
                networks.on |= set(policy.get_FirewallEnabled(profile)?);
                networks.blocks_all |= set(policy.get_BlockAllInboundTraffic(profile)?);
                if policy.get_DefaultInboundAction(profile)? == NET_FW_ACTION_BLOCK {
                    networks.blocks_by_default |= bit;
                }
            }
            Ok(networks)
        }
    }

    pub fn read() -> Result<State> {
        with_com(|| {
            let program = this_program()?;
            let policy = policy()?;
            let mut rules = Vec::new();
            // SAFETY: reads the firewall's rules, which a standard user may.
            each(&unsafe { policy.Rules()? }, |rule| rules.extend(view(&rule)))?;
            Ok(judge(&program, &networks(&policy)?, rules))
        })
    }

    /// What the elevated copy does: turns off the rules that block Orither's own program, and
    /// allows it to hear phones on the local network. It takes nothing from anyone.
    pub fn allow_this_program() -> Result<()> {
        with_com(|| {
            let program = this_program()?;
            let policy = policy()?;
            // SAFETY: changes only rules for this program, and Orither's own.
            unsafe {
                let rules = policy.Rules()?;
                let (mut blocking, mut ours) = (Vec::new(), None);
                each(&rules, |rule| {
                    let Some(seen) = view(&rule) else { return };
                    // Another account's Orither has a program, and a rule, of its own.
                    if !same_program(&seen.program, &program) {
                        return;
                    }
                    if rule.Name().is_ok_and(|name| name == NAME) {
                        ours = Some(rule);
                    } else if seen.blocks && seen.inbound && seen.enabled {
                        blocking.push(rule);
                    }
                })?;
                for rule in blocking {
                    rule.SetEnabled(VARIANT_BOOL(0)).context("turning a blocking rule off")?;
                }
                let new = ours.is_none();
                let rule = match ours {
                    Some(rule) => rule,
                    None => CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?,
                };
                rule.SetName(&BSTR::from(NAME))?;
                rule.SetDescription(&BSTR::from("Lets a phone on your own network reach Orither on this computer."))?;
                rule.SetGrouping(&BSTR::from(GROUP))?;
                rule.SetApplicationName(&BSTR::from(&program))?;
                rule.SetProtocol(NET_FW_IP_PROTOCOL_UDP.0)?;
                rule.SetRemoteAddresses(&BSTR::from("LocalSubnet"))?;
                rule.SetDirection(NET_FW_RULE_DIR_IN)?;
                rule.SetAction(NET_FW_ACTION_ALLOW)?;
                rule.SetProfiles(NET_FW_PROFILE2_ALL.0)?;
                rule.SetEnabled(VARIANT_TRUE)?;
                if new {
                    rules.Add(&rule).context("adding Orither's rule")?;
                }
            }
            Ok(())
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Reading needs no administrator. Every Windows has rules of its own, and one that
        /// is not read is one that Orither neither sees nor turns off.
        #[test]
        fn reads_every_rule_windows_has() {
            with_com(|| {
                // SAFETY: reads of the firewall's rules.
                let rules = unsafe { policy()?.Rules()? };
                let mut read = 0;
                each(&rules, |_| read += 1)?;
                assert!(read > 0);
                assert_eq!(read, unsafe { rules.Count()? });
                Ok(())
            })
            .unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORITHER: &str = r"C:\Users\O'Brien Test\AppData\Local\Orither\orither.exe";
    const PRIVATE: i32 = 2;
    const PUBLIC: i32 = 4;

    fn rule(program: &str, blocks: bool, profiles: i32) -> Rule {
        Rule { program: program.to_owned(), inbound: true, blocks, enabled: true, udp: true, profiles }
    }

    fn home(current: i32) -> Networks {
        Networks { current, on: PROFILES, blocks_by_default: PROFILES, blocks_all: 0 }
    }

    fn blocked(networks: &Networks, rules: Vec<Rule>) -> bool {
        judge(ORITHER, networks, rules).blocked
    }

    #[test]
    fn a_block_beats_an_allow_on_the_network_in_use() {
        let answered_no = || vec![rule(&ORITHER.to_lowercase(), true, PRIVATE | PUBLIC), rule(ORITHER, false, PRIVATE)];
        assert!(blocked(&home(PRIVATE), answered_no()));
        assert!(judge(ORITHER, &home(PRIVATE), answered_no()).fixable);
    }

    #[test]
    fn allowed_on_private_networks_only_is_blocked_on_a_public_one() {
        let ticked_private = || vec![rule(ORITHER, false, PRIVATE), rule(ORITHER, true, PUBLIC)];
        assert!(!blocked(&home(PRIVATE), ticked_private()));
        assert!(blocked(&home(PUBLIC), ticked_private()));
    }

    #[test]
    fn without_a_rule_nothing_gets_in_while_the_firewall_blocks_by_default() {
        assert!(blocked(&home(PRIVATE), vec![]));
        assert!(!blocked(&home(PRIVATE), vec![rule(ORITHER, false, PROFILES)]));
        let open = Networks { current: PRIVATE, on: PROFILES, blocks_by_default: 0, blocks_all: 0 };
        assert!(!blocked(&open, vec![]));
    }

    #[test]
    fn rules_of_other_programs_off_or_outgoing_or_tcp_do_not_count() {
        let mut rules = vec![rule(ORITHER, false, PROFILES), rule(r"C:\other\orither.exe", true, PROFILES)];
        for (inbound, enabled, udp) in [(false, true, true), (true, false, true), (true, true, false)] {
            rules.push(Rule { inbound, enabled, udp, ..rule(ORITHER, true, PROFILES) });
        }
        assert!(!blocked(&home(PRIVATE), rules));
    }

    #[test]
    fn a_path_with_the_long_prefix_is_the_same_program() {
        let long = format!(r"\\?\{ORITHER}");
        assert!(blocked(&home(PRIVATE), vec![rule(&long, true, PROFILES), rule(ORITHER, false, PROFILES)]));
    }

    #[test]
    fn a_firewall_that_is_off_blocks_nothing_and_one_that_blocks_all_cannot_be_fixed() {
        let off = Networks { on: 0, ..home(PRIVATE) };
        assert_eq!(judge(ORITHER, &off, vec![]), State { supported: true, blocked: false, fixable: false });
        let shut = Networks { blocks_all: PRIVATE, ..home(PRIVATE) };
        assert_eq!(judge(ORITHER, &shut, vec![]), State { supported: true, blocked: true, fixable: false });
    }
}
