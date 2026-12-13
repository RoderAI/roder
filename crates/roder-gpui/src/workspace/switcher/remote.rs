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
        if explicit && suggest && !exact && !typed.contains(char::is_whitespace) {
            rows.push(destination(typed));
        }
        rows.extend(matches.into_iter().map(|h| destination(h)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
