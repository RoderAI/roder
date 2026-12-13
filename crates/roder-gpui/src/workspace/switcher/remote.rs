use super::{Choice, Page, Row, Switcher};

impl Switcher {
    pub(super) fn add_destinations(&self, query: &str, suggest: bool, rows: &mut Vec<Row>) {
        let typed = self.query.trim();
        let explicit = matches!(self.page, Page::Ssh)
            || typed.starts_with("ssh://")
            || typed.contains(":/")
            || typed.contains('@');
        let mut matches = self
            .hosts
            .iter()
            .filter(|h| h.to_lowercase().contains(query))
            .collect::<Vec<_>>();
        // A host named "dev" must win over "backup-dev", regardless of config order.
        matches.sort_by_key(|h| {
            let name = h.to_lowercase();
            (*h != typed, name != query, !name.starts_with(query))
        });
        let destination = |host: &str| {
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
        rows.extend(matches.into_iter().map(|h| destination(h)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
