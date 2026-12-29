//! Takes the lock, watches it and undoes it, on either system.

use std::io;
use std::net::Ipv4Addr;

use crate::ipc::error_text;
use crate::journal::{Change, Journal, LockState};
use crate::linux::LinuxError;
use crate::macos::MacosError;
use crate::policy::{Openings, PolicyError, check_fast_path};
use crate::system::{System, ToolError, run_line};
use crate::{linux, macos, nft, pf};

/// Why the lock could not be taken, changed or undone.
#[derive(Debug, thiserror::Error)]
pub enum LockError {
    /// A tool is missing or failed.
    #[error(transparent)]
    Tool(#[from] ToolError),
    /// A step that only Linux has.
    #[error(transparent)]
    Linux(#[from] LinuxError),
    /// A step that only macOS has.
    #[error(transparent)]
    Macos(#[from] MacosError),
    /// hx asked for more than it may open.
    #[error(transparent)]
    Policy(#[from] PolicyError),
    /// The changes cannot be recorded, so they could not be undone.
    #[error("cannot write the state file")]
    WriteState(#[source] io::Error),
    /// Everything is undone, but the record of it stays.
    #[error("cannot remove the state file")]
    RemoveState(#[source] io::Error),
    /// A step failed, and so did undoing the earlier ones.
    #[error("{}; and undoing failed: {}", error_text(step.as_ref()), joined_texts(problems, "; "))]
    NotUndone {
        /// Why the step failed.
        step: Box<LockError>,
        /// What could not be undone.
        problems: Vec<LockError>,
    },
}

/// The texts of several errors as one.
#[must_use]
pub fn joined_texts(errors: &[LockError], separator: &str) -> String {
    let texts: Vec<String> = errors.iter().map(|error| error_text(error)).collect();
    texts.join(separator)
}

/// The systems that hx can lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    /// nftables, iproute2 and systemd-resolved.
    Linux,
    /// pf, route and scutil.
    MacOs,
}

impl Os {
    /// The system that hx was built for.
    pub const CURRENT: Os = if cfg!(target_os = "macos") {
        Os::MacOs
    } else {
        Os::Linux
    };

    fn route_commands(self, tun: &str) -> Vec<String> {
        match self {
            Os::Linux => linux::route_commands(tun),
            Os::MacOs => macos::route_commands(tun),
        }
    }
}

/// The TUN device and the resolver behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunDevice {
    /// The name of the interface.
    pub name: String,
    /// The address that answers every lookup.
    pub resolver: Ipv4Addr,
}

/// What a look at the filter found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    /// As it was loaded.
    Intact,
    /// Something had removed or changed it. It is back.
    Relocked(String),
    /// It is gone, and could not be loaded again.
    Broken(String),
}

/// The filter, the routes and the DNS settings of one run.
pub struct Lock<S> {
    os: Os,
    system: S,
    device: TunDevice,
    openings: Openings,
    journal: Journal,
    state: LockState,
    loaded_filter: String,
}

impl<S: System> Lock<S> {
    /// `state` may hold the changes of a crashed run; they are undone
    /// together with the new ones.
    pub fn new(
        os: Os,
        system: S,
        device: TunDevice,
        openings: Openings,
        journal: Journal,
        state: LockState,
    ) -> Self {
        Self {
            os,
            system,
            device,
            openings,
            journal,
            state,
            loaded_filter: String::new(),
        }
    }

    /// Filter, routes, DNS, in this order. A step that fails undoes the
    /// earlier ones, unless this resumes a crashed run: that lock was on
    /// before, and only `--unlock` may open it. Returns notes about what does
    /// not work here.
    ///
    /// # Errors
    ///
    /// Fails at the first step that does not work. The earlier ones are then
    /// undone, or stay when this resumes a crashed run.
    pub fn apply(&mut self) -> Result<Vec<String>, LockError> {
        let resumed = !self.state.changes.is_empty();
        self.apply_steps().map_err(|err| {
            if resumed {
                let _ = self.mark_orphaned();
                return err;
            }
            let problems = self.undo();
            if problems.is_empty() {
                err
            } else {
                LockError::NotUndone {
                    step: Box::new(err),
                    problems,
                }
            }
        })
    }

    fn apply_steps(&mut self) -> Result<Vec<String>, LockError> {
        let mut notes = Vec::new();
        self.record_change(Change::Filter)?;
        self.load_filter(true)?;
        if self.os == Os::Linux {
            self.loosen_rp_filters()?;
        }
        self.record_change(Change::Tunnel(self.device.name.clone()))?;
        for command in self.os.route_commands(&self.device.name) {
            let v6 = command.contains("::");
            match run_line(&mut self.system, &command) {
                // The filter still drops IPv6 without this route: docs/adrs/ADR-0009-shuttle-tunnel-and-lock.md
                Err(err) if v6 => {
                    notes.push(format!("IPv6 fails slowly: {}", error_text(&err)));
                }
                result => result?,
            }
        }
        self.apply_dns(&mut notes)?;
        Ok(notes)
    }

    fn apply_dns(&mut self, notes: &mut Vec<String>) -> Result<(), LockError> {
        let TunDevice { name, resolver } = self.device.clone();
        match self.os {
            Os::Linux if linux::uses_resolved(&mut self.system) => {
                for command in linux::dns_commands(&name, resolver) {
                    if let Err(err) = run_line(&mut self.system, &command) {
                        notes.push(format!("names may not resolve: {}", error_text(&err)));
                    }
                }
            }
            Os::Linux => {}
            Os::MacOs => {
                self.record_change(Change::Dns)?;
                let script = macos::dns_script(resolver);
                self.system.run("scutil", &[], &script)?;
            }
        }
        Ok(())
    }

    fn record_change(&mut self, change: Change) -> Result<(), LockError> {
        self.state.add(change);
        self.save()
    }

    fn save(&self) -> Result<(), LockError> {
        self.journal
            .write(&self.state)
            .map_err(LockError::WriteState)
    }

    fn load_filter(&mut self, first: bool) -> Result<(), LockError> {
        let TunDevice { name, resolver } = &self.device;
        match self.os {
            Os::Linux => linux::load_filter(&mut self.system, &self.openings, name, *resolver)?,
            Os::MacOs => {
                let token = macos::load_filter(&mut self.system, &self.openings, name, first)?;
                if let Some(token) = token {
                    self.record_change(Change::PfToken(token))?;
                }
            }
        }
        self.loaded_filter = self.read_filter()?;
        Ok(())
    }

    fn read_filter(&mut self) -> Result<String, LockError> {
        match self.os {
            Os::Linux => Ok(linux::read_filter(&mut self.system)?),
            Os::MacOs => Ok(macos::read_filter(&mut self.system)?),
        }
    }

    /// Looks whether the filter is as it was loaded, and loads it again if
    /// it is not.
    pub fn check_filter(&mut self) -> Check {
        let found = match self.read_filter() {
            Ok(text) if text == self.loaded_filter && !text.is_empty() => return Check::Intact,
            Ok(_) => "the rules were changed".to_string(),
            Err(err) => error_text(&err),
        };
        match self.load_filter(false) {
            Ok(()) => Check::Relocked(found),
            Err(err) => {
                let err = error_text(&err);
                Check::Broken(format!("{found}; loading them again failed: {err}"))
            }
        }
    }

    /// Follows a change of the network. Returns whether the local networks
    /// are different now.
    ///
    /// # Errors
    ///
    /// Fails when a tool does, or when a change cannot be recorded.
    pub fn update_openings(&mut self, mut openings: Openings) -> Result<bool, LockError> {
        openings.fast_path = self.openings.fast_path;
        if self.os == Os::Linux {
            self.loosen_rp_filters()?;
        }
        if openings == self.openings {
            return Ok(false);
        }
        let changed = openings.local != self.openings.local;
        self.openings = openings;
        self.load_filter(false)?;
        Ok(changed)
    }

    /// Opens this UDP port of the server for the fast path, and closes any
    /// other one.
    ///
    /// # Errors
    ///
    /// Refuses a port that would open something else, and fails when the filter
    /// cannot be loaded.
    pub fn open_fast_path(&mut self, port: Option<u16>) -> Result<(), LockError> {
        if let Some(port) = port {
            check_fast_path(port)?;
        }
        let before = std::mem::replace(&mut self.openings.fast_path, port);
        if before != port {
            self.load_filter(false).inspect_err(|_| {
                self.openings.fast_path = None;
                self.loaded_filter.clear();
            })?;
        }
        Ok(())
    }

    fn loosen_rp_filters(&mut self) -> Result<(), LockError> {
        for change in linux::read_strict_filters(&self.system) {
            self.record_change(change.clone())?;
            if let Change::RpFilter { interface, .. } = &change {
                linux::loosen_rp_filter(&mut self.system, interface)?;
            }
        }
        Ok(())
    }

    /// What the filter lets through.
    pub fn openings(&self) -> &Openings {
        &self.openings
    }

    /// Notes in the state file that hx is gone.
    ///
    /// # Errors
    ///
    /// Fails when the state file cannot be written.
    pub fn mark_orphaned(&mut self) -> Result<(), LockError> {
        self.state.orphaned = true;
        self.save()
    }

    /// Undoes everything. Returns what did not work.
    pub fn undo(&mut self) -> Vec<LockError> {
        undo(self.os, &mut self.system, &self.journal, &self.state)
    }
}

/// Undoes what `state` records, last change first, and removes the state
/// file if everything worked.
pub fn undo(
    os: Os,
    system: &mut dyn System,
    journal: &Journal,
    state: &LockState,
) -> Vec<LockError> {
    let mut problems = Vec::new();
    for change in state.changes.iter().rev() {
        let result = match os {
            Os::Linux => linux::undo(system, change).map_err(LockError::from),
            Os::MacOs => macos::undo(system, change).map_err(LockError::from),
        };
        problems.extend(result.err());
    }
    if problems.is_empty()
        && let Err(err) = journal.remove()
    {
        problems.push(LockError::RemoveState(err));
    }
    problems
}

/// What `apply` would do, for people.
#[must_use]
pub fn describe(os: Os, openings: &Openings, device: &TunDevice) -> String {
    let TunDevice { name, resolver } = device;
    let (filter, rules, dns) = match os {
        Os::Linux => (
            "nft -f -".to_string(),
            nft::rules(openings, name, *resolver),
            linux::dns_commands(name, *resolver).join("\n") + "\n",
        ),
        Os::MacOs => (
            format!("pfctl -a {} -f -", pf::ANCHOR),
            pf::rules(openings, name),
            format!("scutil <<END\n{}END\n", macos::dns_script(*resolver)),
        ),
    };
    let routes = os.route_commands(name).join("\n");
    format!(
        "# Packet filter: {filter}\n{rules}\n# Routes\n{routes}\n\n# DNS{}\n{dns}",
        match os {
            Os::Linux => ", when systemd-resolved runs",
            Os::MacOs => "",
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::samples::{networks, policy};
    use crate::system::fake::FakeSystem;

    struct Setup {
        dir: tempfile::TempDir,
        lock: Lock<FakeSystem>,
    }

    fn openings(connected: &str) -> Openings {
        Openings::new(&policy(true, &[]), &networks(&[connected]))
    }

    fn setup(os: Os) -> Setup {
        let dir = tempfile::tempdir().unwrap();
        let mut system = FakeSystem::default();
        system.answer("nft list", "the table", "");
        system.answer("pfctl -s rules", "anchor \"com.apple/*\" all\n", "");
        system.answer("pfctl -s info", "Status: Enabled for 0 days\n", "");
        system.answer(
            "pfctl -a com.apple/000.hx-shuttle -s rules",
            "the rules",
            "",
        );
        system.answer("pfctl -E", "", "pf enabled\nToken : 42\n");
        system
            .files
            .insert("/sys/class/net/hxtun0/type".into(), "65534".into());
        system.tools.push("resolvectl".into());
        let device = TunDevice {
            name: "hxtun0".into(),
            resolver: "198.18.0.2".parse().unwrap(),
        };
        let state = LockState {
            host: "vps".into(),
            server: "203.0.113.1:22".parse().unwrap(),
            pid: 1,
            orphaned: false,
            changes: vec![],
        };
        let journal = Journal::new(dir.path());
        let lock = Lock::new(
            os,
            system,
            device,
            openings("192.168.1.62/24"),
            journal,
            state,
        );
        Setup { dir, lock }
    }

    fn saved(setup: &Setup) -> Option<LockState> {
        Journal::new(setup.dir.path()).read().unwrap()
    }

    #[test]
    fn linux_steps_come_in_order_and_are_undone() {
        let mut setup = setup(Os::Linux);
        assert_eq!(setup.lock.apply().unwrap(), Vec::<String>::new());
        let log = &setup.lock.system.log;
        let at = |start: &str| log.iter().position(|line| line.starts_with(start)).unwrap();
        assert!(at("nft -f -") < at("ip route add 0.0.0.0/1 dev hxtun0"));
        assert!(at("ip -6 route add 8000::/1 dev hxtun0") < at("resolvectl dns hxtun0"));
        assert_eq!(
            saved(&setup).unwrap().changes,
            [Change::Filter, Change::Tunnel("hxtun0".into())]
        );
        setup.lock.system.log.clear();
        assert!(setup.lock.undo().is_empty());
        assert_eq!(setup.lock.system.log, ["ip link del hxtun0", "nft -f -"]);
        assert_eq!(saved(&setup), None);
    }

    #[test]
    fn macos_steps_come_in_order_and_are_undone() {
        let mut setup = setup(Os::MacOs);
        assert_eq!(setup.lock.apply().unwrap(), Vec::<String>::new());
        let log = &setup.lock.system.log;
        let at = |start: &str| log.iter().position(|line| line.starts_with(start)).unwrap();
        assert!(at("pfctl -a com.apple/000.hx-shuttle -f -") < at("pfctl -E"));
        assert!(at("pfctl -E") < at("pfctl -F states"));
        assert!(at("pfctl -F states") < at("route -n add -inet -net 0.0.0.0/1"));
        assert!(at("route -n add -inet6 -net 8000::/1") < at("scutil"));
        setup.lock.system.log.clear();
        assert!(setup.lock.undo().is_empty());
        let log = &setup.lock.system.log;
        assert_eq!(log.first().unwrap(), "scutil ");
        assert!(setup.lock.system.ran("pfctl -X 42"));
        assert_eq!(
            log.last().unwrap(),
            "pfctl -a com.apple/000.hx-shuttle -F all"
        );
    }

    #[test]
    fn a_failure_at_any_step_undoes_the_earlier_ones() {
        let steps = [
            (Os::Linux, "nft -f"),
            (Os::Linux, "ip route add 0.0.0.0/1"),
            (Os::Linux, "ip route add 128.0.0.0/1"),
            (Os::MacOs, "pfctl -E"),
            (Os::MacOs, "pfctl -F states"),
            (Os::MacOs, "route -n add -inet -net 0.0.0.0/1"),
        ];
        for (os, step) in steps {
            let mut setup = setup(os);
            setup.lock.system.fails.push(step.into());
            assert!(setup.lock.apply().is_err(), "{step}");
            let undone = match os {
                Os::Linux => {
                    setup
                        .lock
                        .system
                        .log
                        .iter()
                        .filter(|l| *l == "nft -f -")
                        .count()
                        == 2
                }
                Os::MacOs => setup
                    .lock
                    .system
                    .ran("pfctl -a com.apple/000.hx-shuttle -F all"),
            };
            assert!(undone, "{step}");
        }
    }

    #[test]
    fn a_failed_resume_keeps_the_old_lock() {
        let mut setup = setup(Os::Linux);
        setup.lock.state.changes = vec![Change::Filter];
        setup.lock.system.fails.push("ip route add 128".into());
        assert!(setup.lock.apply().is_err());
        assert!(!setup.lock.system.ran("ip link del"));
        let state = saved(&setup).unwrap();
        assert!(state.orphaned);
        assert_eq!(state.changes.len(), 2);
    }

    #[test]
    fn a_problem_while_undoing_keeps_the_state_file() {
        let mut setup = setup(Os::MacOs);
        setup.lock.apply().unwrap();
        setup.lock.system.fails.push("pfctl -X".into());
        assert_eq!(setup.lock.undo().len(), 1);
        assert!(saved(&setup).is_some());
    }

    #[test]
    fn missing_ipv6_and_resolved_problems_are_notes() {
        let mut setup = setup(Os::Linux);
        setup.lock.system.fails.push("ip -6".into());
        setup.lock.system.fails.push("resolvectl domain".into());
        let notes = setup.lock.apply().unwrap();
        assert_eq!(notes.len(), 3, "{notes:?}");
    }

    #[test]
    fn a_filter_that_disappeared_is_loaded_again() {
        for (os, listing) in [
            (Os::Linux, "nft list"),
            (Os::MacOs, "pfctl -a com.apple/000.hx-shuttle -s rules"),
        ] {
            let mut setup = setup(os);
            setup.lock.apply().unwrap();
            assert_eq!(setup.lock.check_filter(), Check::Intact);
            setup.lock.system.answer(listing, "something else", "");
            assert!(matches!(setup.lock.check_filter(), Check::Relocked(_)));
            assert_eq!(setup.lock.check_filter(), Check::Intact);
        }
    }

    #[test]
    fn a_disabled_pf_is_enabled_again_with_a_token_to_release() {
        let mut setup = setup(Os::MacOs);
        setup.lock.apply().unwrap();
        setup
            .lock
            .system
            .answer("pfctl -s info", "Status: Disabled\n", "");
        setup.lock.system.answer("pfctl -E", "", "Token : 43\n");
        assert!(matches!(setup.lock.check_filter(), Check::Broken(_)));
        assert!(
            saved(&setup)
                .unwrap()
                .changes
                .contains(&Change::PfToken("43".into()))
        );
    }

    #[test]
    fn replaced_main_rules_are_loaded_only_if_they_reach_the_anchor() {
        let mut setup = setup(Os::MacOs);
        setup.lock.system.answer("pfctl -s rules", "pass all\n", "");
        setup
            .lock
            .system
            .files
            .insert("/etc/pf.conf".into(), "pass all\n".into());
        assert!(matches!(
            setup.lock.apply(),
            Err(LockError::Macos(MacosError::ForeignRules))
        ));
        assert!(!setup.lock.system.ran("pfctl -f"));
    }

    #[test]
    fn a_new_network_changes_the_openings() {
        let mut setup = setup(Os::Linux);
        setup.lock.apply().unwrap();
        let same = openings("192.168.1.62/24");
        assert!(!setup.lock.update_openings(same).unwrap());
        let other = openings("10.1.2.3/24");
        assert!(setup.lock.update_openings(other).unwrap());
        let rules = setup
            .lock
            .system
            .inputs
            .iter()
            .rfind(|i| i.contains("set local"))
            .unwrap();
        assert!(rules.contains("10.1.2.0/24") && !rules.contains("192.168.1.0/24"));
    }

    #[test]
    fn the_fast_path_survives_a_new_network_until_it_is_closed() {
        let mut setup = setup(Os::Linux);
        setup.lock.apply().unwrap();
        assert!(setup.lock.open_fast_path(Some(53)).is_err());
        setup.lock.open_fast_path(Some(60001)).unwrap();
        setup.lock.update_openings(openings("10.1.2.3/24")).unwrap();
        let is_open = |setup: &Setup| {
            let mut inputs = setup.lock.system.inputs.iter();
            let rules = inputs.rfind(|input| input.contains("set fast")).unwrap();
            rules.contains("elements = { 203.0.113.1 . 60001 }")
        };
        assert!(is_open(&setup));
        setup.lock.open_fast_path(None).unwrap();
        assert!(!is_open(&setup));
    }

    #[test]
    fn describe_names_every_part() {
        for os in [Os::Linux, Os::MacOs] {
            let setup = setup(os);
            let text = describe(os, setup.lock.openings(), &setup.lock.device);
            for part in [
                "# Packet filter",
                "203.0.113.1",
                "# Routes",
                "0.0.0.0/1",
                "# DNS",
            ] {
                assert!(text.contains(part), "{part}");
            }
        }
    }
}
