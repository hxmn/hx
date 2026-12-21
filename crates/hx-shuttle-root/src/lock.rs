//! Takes the lock, watches it and undoes it, on either system.

use std::net::Ipv4Addr;

use crate::journal::{Change, Journal, State};
use crate::policy::{Openings, check_fast_path};
use crate::system::System;
use crate::{linux, macos, nft, pf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    MacOs,
}

impl Os {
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
pub struct Tunnel {
    pub name: String,
    pub resolver: Ipv4Addr,
}

/// What a look at the filter found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    Intact,
    /// Something had removed or changed it. It is back.
    Relocked(String),
    /// It is gone, and could not be loaded again.
    Broken(String),
}

pub struct Lock<S> {
    os: Os,
    system: S,
    tunnel: Tunnel,
    openings: Openings,
    journal: Journal,
    state: State,
    /// The filter as the kernel showed it right after loading.
    loaded: String,
}

impl<S: System> Lock<S> {
    /// `state` may hold the changes of a crashed run; they are undone
    /// together with the new ones.
    pub fn new(
        os: Os,
        system: S,
        tunnel: Tunnel,
        openings: Openings,
        journal: Journal,
        state: State,
    ) -> Self {
        Self {
            os,
            system,
            tunnel,
            openings,
            journal,
            state,
            loaded: String::new(),
        }
    }

    /// Filter, routes, DNS, in this order. A step that fails undoes the
    /// earlier ones, unless this resumes a crashed run: that lock was on
    /// before, and only `--unlock` may open it. Returns notes about what does
    /// not work here.
    pub fn apply(&mut self) -> Result<Vec<String>, String> {
        let resumed = !self.state.changes.is_empty();
        self.steps().map_err(|err| {
            if resumed {
                let _ = self.orphan();
                return err;
            }
            let problems = self.undo();
            if problems.is_empty() {
                err
            } else {
                format!("{err}; and undoing failed: {}", problems.join("; "))
            }
        })
    }

    fn steps(&mut self) -> Result<Vec<String>, String> {
        let mut notes = Vec::new();
        self.record(Change::Filter)?;
        self.load(true)?;
        if self.os == Os::Linux {
            self.loosen_rp_filters()?;
        }
        self.record(Change::Tunnel(self.tunnel.name.clone()))?;
        for command in self.os.route_commands(&self.tunnel.name) {
            let v6 = command.contains("::");
            match self.run(&command) {
                // Without this route IPv6 still ends at the filter.
                Err(err) if v6 => notes.push(format!("IPv6 fails slowly: {err}")),
                result => result?,
            }
        }
        self.dns(&mut notes)?;
        Ok(notes)
    }

    fn dns(&mut self, notes: &mut Vec<String>) -> Result<(), String> {
        let Tunnel { name, resolver } = self.tunnel.clone();
        match self.os {
            Os::Linux if linux::uses_resolved(&mut self.system) => {
                for command in linux::dns_commands(&name, resolver) {
                    if let Err(err) = self.run(&command) {
                        notes.push(format!("names may not resolve: {err}"));
                    }
                }
            }
            Os::Linux => {}
            Os::MacOs => {
                self.record(Change::Dns)?;
                let script = macos::dns_script(resolver);
                self.system.run("scutil", &[], &script)?;
            }
        }
        Ok(())
    }

    fn run(&mut self, command: &str) -> Result<(), String> {
        let words: Vec<&str> = command.split(' ').collect();
        self.system.run(words[0], &words[1..], "").map(|_| ())
    }

    fn record(&mut self, change: Change) -> Result<(), String> {
        self.state.add(change);
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        self.journal
            .write(&self.state)
            .map_err(|err| format!("cannot write the state file: {err}"))
    }

    fn load(&mut self, first: bool) -> Result<(), String> {
        let Tunnel { name, resolver } = &self.tunnel;
        match self.os {
            Os::Linux => linux::load_filter(&mut self.system, &self.openings, name, *resolver)?,
            Os::MacOs => {
                let token = macos::load_filter(&mut self.system, &self.openings, name, first)?;
                if let Some(token) = token {
                    self.record(Change::PfToken(token))?;
                }
            }
        }
        self.loaded = self.filter_text()?;
        Ok(())
    }

    fn filter_text(&mut self) -> Result<String, String> {
        match self.os {
            Os::Linux => linux::filter_text(&mut self.system),
            Os::MacOs => macos::filter_text(&mut self.system),
        }
    }

    /// Looks whether the filter is as it was loaded, and loads it again if
    /// it is not.
    pub fn check(&mut self) -> Check {
        let found = match self.filter_text() {
            Ok(text) if text == self.loaded && !text.is_empty() => return Check::Intact,
            Ok(_) => "the rules were changed".to_string(),
            Err(err) => err,
        };
        match self.load(false) {
            Ok(()) => Check::Relocked(found),
            Err(err) => Check::Broken(format!("{found}; loading them again failed: {err}")),
        }
    }

    /// Follows a change of the network. Returns whether the local networks
    /// are different now.
    pub fn update(&mut self, mut openings: Openings) -> Result<bool, String> {
        openings.fast_path = self.openings.fast_path;
        if self.os == Os::Linux {
            self.loosen_rp_filters()?;
        }
        if openings == self.openings {
            return Ok(false);
        }
        let changed = openings.local != self.openings.local;
        self.openings = openings;
        self.load(false)?;
        Ok(changed)
    }

    /// Opens this UDP port of the server for the fast path, and closes any
    /// other one.
    pub fn fast_path(&mut self, port: Option<u16>) -> Result<(), String> {
        if let Some(port) = port {
            check_fast_path(port)?;
        }
        let before = std::mem::replace(&mut self.openings.fast_path, port);
        if before != port {
            self.load(false).inspect_err(|_| {
                // The next check loads what is meant to be there.
                self.openings.fast_path = None;
                self.loaded.clear();
            })?;
        }
        Ok(())
    }

    fn loosen_rp_filters(&mut self) -> Result<(), String> {
        for change in linux::strict_rp_filters(&self.system) {
            self.record(change.clone())?;
            if let Change::RpFilter { interface, .. } = &change {
                linux::loosen_rp_filter(&mut self.system, interface)?;
            }
        }
        Ok(())
    }

    pub fn local(&self) -> &Openings {
        &self.openings
    }

    /// Notes in the state file that hx is gone.
    pub fn orphan(&mut self) -> Result<(), String> {
        self.state.orphaned = true;
        self.save()
    }

    /// Undoes everything. Returns what did not work.
    pub fn undo(&mut self) -> Vec<String> {
        undo(self.os, &mut self.system, &self.journal, &self.state)
    }
}

/// Undoes what `state` records, last change first, and removes the state
/// file if everything worked.
pub fn undo(os: Os, system: &mut dyn System, journal: &Journal, state: &State) -> Vec<String> {
    let mut problems = Vec::new();
    for change in state.changes.iter().rev() {
        let result = match os {
            Os::Linux => linux::undo(system, change),
            Os::MacOs => macos::undo(system, change),
        };
        problems.extend(result.err());
    }
    if problems.is_empty()
        && let Err(err) = journal.remove()
    {
        problems.push(format!("cannot remove the state file: {err}"));
    }
    problems
}

/// What `apply` would do, for people.
pub fn describe(os: Os, openings: &Openings, tunnel: &Tunnel) -> String {
    let Tunnel { name, resolver } = tunnel;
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
    use crate::policy::samples::{nets, policy};
    use crate::system::fake::FakeSystem;

    struct Setup {
        dir: tempfile::TempDir,
        lock: Lock<FakeSystem>,
    }

    fn openings(connected: &str) -> Openings {
        Openings::new(&policy(true, &[]), &nets(&[connected]))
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
        let tunnel = Tunnel {
            name: "hxtun0".into(),
            resolver: "198.18.0.2".parse().unwrap(),
        };
        let state = State {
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
            tunnel,
            openings("192.168.1.62/24"),
            journal,
            state,
        );
        Setup { dir, lock }
    }

    fn saved(setup: &Setup) -> Option<State> {
        Journal::new(setup.dir.path()).read().unwrap()
    }

    #[test]
    fn linux_steps_come_in_order_and_are_undone() {
        let mut setup = setup(Os::Linux);
        assert_eq!(setup.lock.apply(), Ok(vec![]));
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
        assert_eq!(setup.lock.apply(), Ok(vec![]));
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
            assert_eq!(setup.lock.check(), Check::Intact);
            setup.lock.system.answer(listing, "something else", "");
            assert!(matches!(setup.lock.check(), Check::Relocked(_)));
            assert_eq!(setup.lock.check(), Check::Intact);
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
        // The fake stays disabled, so the new look at it fails.
        assert!(matches!(setup.lock.check(), Check::Broken(_)));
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
        assert!(setup.lock.apply().unwrap_err().contains("com.apple/*"));
        assert!(!setup.lock.system.ran("pfctl -f"));
    }

    #[test]
    fn a_new_network_changes_the_openings() {
        let mut setup = setup(Os::Linux);
        setup.lock.apply().unwrap();
        assert_eq!(setup.lock.update(openings("192.168.1.62/24")), Ok(false));
        assert_eq!(setup.lock.update(openings("10.1.2.3/24")), Ok(true));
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
        assert!(setup.lock.fast_path(Some(53)).is_err());
        setup.lock.fast_path(Some(60001)).unwrap();
        setup.lock.update(openings("10.1.2.3/24")).unwrap();
        let is_open = |setup: &Setup| {
            let mut inputs = setup.lock.system.inputs.iter();
            let rules = inputs.rfind(|input| input.contains("set fast")).unwrap();
            rules.contains("elements = { 203.0.113.1 . 60001 }")
        };
        assert!(is_open(&setup));
        setup.lock.fast_path(None).unwrap();
        assert!(!is_open(&setup));
    }

    #[test]
    fn describe_names_every_part() {
        for os in [Os::Linux, Os::MacOs] {
            let setup = setup(os);
            let text = describe(os, setup.lock.local(), &setup.lock.tunnel);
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
