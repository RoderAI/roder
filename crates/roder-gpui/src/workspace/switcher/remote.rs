use super::{Choice, Page, Row, Switcher};

const SANDBOX_SEARCH: &[&str] = &[
    "sandboxes",
    "boat",
    "sign in to boat",
    "connect to boat",
    "sandbox providers",
];

impl Switcher {
    pub(super) fn add_sandboxes(&self, query: &str, rows: &mut Vec<Row>) {
        if [
            "devices",
            "remote machines",
            "computesdk",
            "connect via ssh",
            "ssh",
            "set up project via ssh",
        ]
        .iter()
        .chain(SANDBOX_SEARCH)
        .any(|name| name.starts_with(query))
        {
            let index = if query.is_empty() { rows.len() } else { 0 };
            rows.insert(
                index,
                (Choice::Sandboxes, "Sandboxes".into(), "Providers ›".into()),
            );
        }
    }

    pub(super) fn provider_rows(&self, query: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        if SANDBOX_SEARCH.iter().any(|name| name.starts_with(query)) {
            rows.push((
                Choice::Boat(super::boat::Action::List),
                "Boat".into(),
                "Sign in or connect ›".into(),
            ));
        }
        if "computesdk".starts_with(query) {
            rows.push(super::compute::provider());
        }
        if "connect via ssh".contains(query) || "set up project via ssh".contains(query) {
            rows.push((Choice::Connect, "SSH".into(), "Connect or set up ›".into()));
        }
        if !query.is_empty() {
            self.add_destinations(query, true, &mut rows);
        }
        rows
    }

    pub(super) fn back(&mut self) -> bool {
        let parent = match self.page {
            Page::SshProgress(..) => Page::SetupSsh,
            Page::SetupSsh => Page::Ssh,
            Page::Compute(_) | Page::Boat(_) | Page::Ssh => Page::Sandboxes,
            Page::Sandboxes | Page::Themes(_) => Page::All,
            _ => return false,
        };
        self.open(parent);
        true
    }

    pub(super) fn add_destinations(&self, query: &str, suggest: bool, rows: &mut Vec<Row>) {
        let typed = self.query.trim();
        let explicit = matches!(self.page, Page::Ssh | Page::SetupSsh)
            || typed.starts_with("ssh://")
            || typed.contains(":/")
            || typed.contains('@');
        let mut matches = self
            .hosts
            .iter()
            .filter(|h| {
                !h.starts_with("boat://")
                    && !h.starts_with("computesdk://")
                    && (!matches!(self.page, Page::SetupSsh) || !h.contains('/'))
            })
            .filter(|h| h.to_lowercase().contains(query))
            .collect::<Vec<_>>();
        // A host named "dev" must win over "backup-dev", regardless of config order.
        matches.sort_by_key(|h| {
            let name = h.to_lowercase();
            (*h != typed, name != query, !name.starts_with(query))
        });
        let destination = |host: &str| {
            if matches!(self.page, Page::SetupSsh) {
                return (
                    Choice::CloneSsh(host.into()),
                    format!("Set up project on {host}"),
                    "SSH".into(),
                );
            }
            (
                Choice::Ssh(host.to_owned()),
                format!("Connect to {host}"),
                "SSH".into(),
            )
        };
        let exact = matches.first().is_some_and(|h| h.to_lowercase() == query);
        let address = typed.strip_prefix("ssh://").unwrap_or(typed);
        let authority = address.split('/').next().unwrap_or_default();
        if explicit && suggest && !exact && !authority.contains(char::is_whitespace) {
            rows.push(destination(typed));
        }
        if exact
            && matches!(self.page, Page::All)
            && let Some(index) = rows.iter().position(|r| matches!(r.0, Choice::Sandboxes))
        {
            rows.insert(index, destination(matches.remove(0)));
        }
        rows.extend(matches.into_iter().map(|h| destination(h)));
        if matches!(self.page, Page::Ssh) && "set up project via ssh".contains(query) {
            rows.insert(
                0,
                (
                    Choice::SetupSsh,
                    "Set up project via SSH".into(),
                    "Git clone ›".into(),
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandboxes_groups_providers_and_preserves_exact_host_search() {
        let mut s = Switcher {
            hosts: vec!["dev".into()],
            ..Default::default()
        };
        let mut rows = Vec::new();
        s.add_actions("", &mut rows, None);
        assert!(rows.iter().any(|r| matches!(r.0, Choice::Sandboxes)));
        assert!(!rows.iter().any(|r| matches!(
            r.0,
            Choice::Boat(_) | Choice::Ssh(_) | Choice::Connect | Choice::SetupSsh
        )));
        rows.clear();
        s.replace(None, "dev");
        s.add_actions("dev", &mut rows, None);
        assert!(matches!(&rows[0].0,Choice::Ssh(host) if host=="dev"));
        s.open(Page::Sandboxes);
        let providers = s.provider_rows("");
        assert_eq!(
            providers.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
            ["Boat", "ComputeSDK", "SSH"]
        );
        assert!(matches!(s.provider_rows("ssh")[0].0, Choice::Connect));
        s.open(Page::Ssh);
        rows.clear();
        s.add_actions("", &mut rows, None);
        assert!(matches!(rows[0].0, Choice::SetupSsh));
        assert!(s.back() && matches!(s.page, Page::Sandboxes));
        s.open(Page::Boat(super::super::boat::Screen::SignedOut));
        assert!(s.back() && matches!(s.page, Page::Sandboxes));
        assert!(s.back() && matches!(s.page, Page::All));
        assert!(!s.back());
    }

    #[test]
    fn explicit_ssh_paths_preserve_spaces_but_hosts_cannot_contain_spaces() {
        for typed in [
            "ssh://host/Work Project",
            "host:/Work Project",
            "me@host/Work Project",
        ] {
            let mut switcher = Switcher::default();
            switcher.replace(None, typed);
            let mut rows = Vec::new();
            switcher.add_actions(&typed.to_lowercase(), &mut rows, None);
            assert!(matches!(&rows[0].0, Choice::Ssh(destination) if destination == typed));
        }
        let mut switcher = Switcher::default();
        switcher.replace(None, "ssh://bad host/project");
        let mut rows = Vec::new();
        switcher.add_actions("ssh://bad host/project", &mut rows, None);
        assert!(rows.is_empty());
    }

    #[test]
    fn switcher_requires_ssh_intent_for_unknown_hosts_and_prioritizes_exact_aliases() {
        let mut s = Switcher {
            hosts: vec!["backup-dev".into(), "dev".into(), "developer".into()],
            ..Default::default()
        };
        let mut rows = Vec::new();
        s.replace(None, "lost thread");
        s.add_actions("lost thread", &mut rows, None);
        assert!(rows.is_empty());
        s.open(Page::Ssh);
        s.replace(None, "dev");
        s.add_actions("dev", &mut rows, None);
        assert_eq!(
            rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
            [
                "Connect to dev",
                "Connect to developer",
                "Connect to backup-dev"
            ]
        );
        rows.clear();
        s.replace(Some(0..3), "other");
        s.add_actions("other", &mut rows, None);
        assert_eq!(rows[0].1, "Connect to other");
    }
}
