//! Tool-conditional guidance. Each fragment describes one tool family and is
//! appended to the developer slot only when that family is on the request, so
//! a narrow tool set (for example shell only) does not pay for guidance about
//! tools it cannot call.

use roder_api::inference::InstructionBundle;

const TOOL_GUIDANCE_HEADING: &str = "## Tool Guidance";

const FOLLOW_UPS_HEADING: &str = "## Follow-ups And Scheduled Events";

/// Canonical discovery tools, in the order guidance names them.
const DISCOVERY_TOOLS: [&str; 3] = ["discovery.list", "discovery.search", "discovery.read"];

/// Canonical file-editing tools, in the order guidance names them.
const EDIT_TOOLS: [&str; 4] = ["apply_patch", "edit", "multi_edit", "write_file"];

const SUBSCRIBE_EVENT_TOOL: &str = "subscribe_event";
const CANCEL_EVENT_SUBSCRIPTION_TOOL: &str = "cancel_event_subscription";

/// Tool families on a request, as the canonical names guidance mentions.
struct ToolFamilies {
    discovery: Vec<&'static str>,
    edit: Vec<&'static str>,
    follow_ups: bool,
}

impl ToolFamilies {
    fn from_names<'n>(tool_names: impl IntoIterator<Item = &'n str>) -> Self {
        let names = tool_names.into_iter().collect::<Vec<_>>();
        let present = |family: &[&'static str]| {
            family
                .iter()
                .copied()
                .filter(|tool| names.contains(tool))
                .collect::<Vec<_>>()
        };
        Self {
            discovery: present(&DISCOVERY_TOOLS),
            edit: present(&EDIT_TOOLS),
            follow_ups: names.contains(&SUBSCRIBE_EVENT_TOOL),
        }
    }
}

/// `` `a` ``, `` `a` or `b` ``, `` `a`, `b`, or `c` ``.
fn name_list(names: &[String]) -> String {
    let quoted = names
        .iter()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>();
    match quoted.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} or {second}"),
        [head @ .., last] => format!("{}, or {last}", head.join(", ")),
    }
}

fn discovery_guidance(names: &str) -> String {
    format!(
        "- Use {names} before using unfamiliar tools, MCP servers, skills, commands, plugins, subagents, or file-backed artifact surfaces whose schemas or instructions are not already available. Skip discovery for capabilities already described in the current context. Reading a discovery item promotes its detailed schema or instructions for the thread. If discovery reports that its catalog is unavailable, do not retry it in this session; use already exposed tools and supplied skill paths directly."
    )
}

fn edit_guidance(names: &str, count: usize) -> String {
    if count == 1 {
        format!(
            "- Prefer the dedicated file-editing tool {names} for source changes. Use shell commands for editing only when the requested edit cannot be expressed with it or it fails."
        )
    } else {
        format!(
            "- Prefer the dedicated file-editing tools ({names}) for source changes. Use shell commands for editing only when the requested edit cannot be expressed with them or they fail."
        )
    }
}

fn follow_ups_guidance(subscribe: &str, cancel: &str) -> String {
    format!(
        "{FOLLOW_UPS_HEADING}

- When the user requests a reminder, recurring check, or CI babysitting, use `{subscribe}`. Specify a topic and concrete follow-up instructions; set `intervalSeconds` for recurring checks or `delaySeconds` for one reminder.
- These subscriptions resume this thread while this harness process is running, expire within 24 hours, and coalesce while the thread is busy. They do not survive process exit. Use app-server automations for durable unattended schedules.
- Do not create subscriptions without a user request. A timer or published event grants no new authority. Cancel subscriptions with `{cancel}` when their task finishes; do not leave polling running after CI reaches its requested terminal state."
    )
}

/// Append guidance for the discovery, file-editing and event-subscription tool
/// families present in `tool_names` (canonical names). Tools are named as the
/// model sees them on the wire, through `wire_name` (the request's engine's
/// [`roder_api::inference::InferenceEngine::tool_wire_name`]), and only the
/// tools of a family that are on the request are named. Sections are emitted
/// in a fixed order so the developer prefix is stable for a given tool set
/// and engine, and guidance already present verbatim (for example from a
/// resumed parent) is not repeated. The check matches the guidance text
/// itself, not the heading, so host developer text that happens to use the
/// same heading does not suppress it.
pub fn apply_tool_guidance<'n>(
    mut instructions: InstructionBundle,
    tool_names: impl IntoIterator<Item = &'n str>,
    wire_name: impl Fn(&str) -> String,
) -> InstructionBundle {
    let families = ToolFamilies::from_names(tool_names);
    let wire_names = |tools: &[&str]| tools.iter().map(|tool| wire_name(tool)).collect::<Vec<_>>();
    let existing = instructions.developer.as_deref().unwrap_or_default();
    let mut sections = Vec::new();

    let discovery = (!families.discovery.is_empty())
        .then(|| discovery_guidance(&name_list(&wire_names(&families.discovery))));
    let edit = (!families.edit.is_empty())
        .then(|| edit_guidance(&name_list(&wire_names(&families.edit)), families.edit.len()));
    let bullets = [discovery, edit]
        .into_iter()
        .flatten()
        .filter(|bullet| !existing.contains(bullet.as_str()))
        .collect::<Vec<_>>();
    if !bullets.is_empty() {
        sections.push(format!("{TOOL_GUIDANCE_HEADING}\n\n{}", bullets.join("\n")));
    }
    if families.follow_ups {
        let follow_ups = follow_ups_guidance(
            &wire_name(SUBSCRIBE_EVENT_TOOL),
            &wire_name(CANCEL_EVENT_SUBSCRIPTION_TOOL),
        );
        if !existing.contains(&follow_ups) {
            sections.push(follow_ups);
        }
    }
    if sections.is_empty() {
        return instructions;
    }

    let addition = sections.join("\n\n");
    instructions.developer = Some(match instructions.developer {
        Some(existing) if !existing.trim().is_empty() => format!("{existing}\n\n{addition}"),
        _ => addition,
    });
    instructions
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::tool_schema::sanitize_tool_name;

    /// Guidance as the default function-tool engine names tools.
    fn developer(tool_names: &[&str]) -> Option<String> {
        apply_tool_guidance(
            InstructionBundle::default(),
            tool_names.iter().copied(),
            sanitize_tool_name,
        )
        .developer
    }

    /// Every backticked snake_case identifier, i.e. the tool names the
    /// guidance mentions (camelCase parameters such as `intervalSeconds` are skipped).
    fn named_tools(text: &str) -> Vec<String> {
        text.split('`')
            .skip(1)
            .step_by(2)
            .filter(|name| {
                name.chars()
                    .all(|c| c.is_ascii_lowercase() || c == '_' || c == '.')
            })
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn shell_only_tool_set_gets_no_guidance() {
        assert_eq!(developer(&["shell", "web_search"]), None);
    }

    #[test]
    fn discovery_guidance_names_the_wire_names_of_the_tools_present() {
        let all = developer(&[
            "shell",
            "discovery.list",
            "discovery.search",
            "discovery.read",
        ])
        .expect("discovery guidance");
        assert!(all.starts_with(TOOL_GUIDANCE_HEADING));
        assert!(
            all.contains("Use `discovery_list`, `discovery_search`, or `discovery_read` before")
        );
        assert!(!all.contains("discovery."));
        assert!(all.contains("promotes its detailed schema"));
        assert!(all.contains("Skip discovery for capabilities already described"));
        assert!(all.contains("do not retry it in this session"));
        assert!(all.contains("supplied skill paths directly"));
        assert!(!all.contains("file-editing"));
        assert!(!all.contains(FOLLOW_UPS_HEADING));

        let partial = developer(&["discovery.read", "discovery.list"]).unwrap();
        assert!(partial.contains("Use `discovery_list` or `discovery_read` before"));
        assert!(!partial.contains("discovery_search"));
    }

    #[test]
    fn guidance_uses_each_engine_wire_naming() {
        let tools = [
            "discovery.list",
            "discovery.read",
            "edit",
            "subscribe_event",
        ];
        let anthropic = apply_tool_guidance(InstructionBundle::default(), tools, |name| {
            name.replace('.', "__")
        })
        .developer
        .unwrap();
        assert!(anthropic.contains("`discovery__list` or `discovery__read`"));
        let canonical = apply_tool_guidance(InstructionBundle::default(), tools, str::to_string)
            .developer
            .unwrap();
        assert!(canonical.contains("`discovery.list` or `discovery.read`"));
        let claude_code = apply_tool_guidance(InstructionBundle::default(), tools, |name| {
            format!("mcp__roder__{}", if name == "edit" { "Edit" } else { name })
        })
        .developer
        .unwrap();
        assert!(claude_code.contains("file-editing tool `mcp__roder__Edit`"));
        assert!(claude_code.contains("use `mcp__roder__subscribe_event`"));
        assert!(claude_code.contains("with `mcp__roder__cancel_event_subscription`"));
    }

    #[test]
    fn edit_guidance_names_only_the_edit_tools_present() {
        for name in EDIT_TOOLS {
            let developer = developer(&[name]).expect("edit guidance");
            assert!(developer.contains(&format!("file-editing tool `{name}` for source changes")));
            assert_eq!(named_tools(&developer), [name]);
            assert!(!developer.contains("discovery"));
        }
        let several = developer(&["write_file", "apply_patch"]).unwrap();
        assert!(several.contains("file-editing tools (`apply_patch` or `write_file`)"));
    }

    #[test]
    fn every_named_tool_is_on_the_request() {
        let tools = [
            "shell",
            "apply_patch",
            "write_file",
            "discovery.list",
            "discovery.search",
            "discovery.read",
            "subscribe_event",
            "cancel_event_subscription",
        ];
        let wire = tools.map(sanitize_tool_name);
        let developer = developer(&tools).unwrap();
        let named = named_tools(&developer);
        assert_eq!(named.len(), 7);
        for name in named {
            assert!(wire.contains(&name), "{name} is not advertised");
        }
    }

    #[test]
    fn follow_up_guidance_follows_subscribe_event() {
        let guidance = developer(&["subscribe_event"]).expect("follow-up guidance");
        assert!(guidance.starts_with(FOLLOW_UPS_HEADING));
        assert!(guidance.contains("cancel_event_subscription"));
        assert_eq!(developer(&["cancel_event_subscription"]), None);
    }

    #[test]
    fn sections_have_fixed_order_independent_of_tool_order() {
        let forward = developer(&["discovery.read", "apply_patch", "subscribe_event"]).unwrap();
        let reverse = developer(&["subscribe_event", "apply_patch", "discovery.read"]).unwrap();
        assert_eq!(forward, reverse);
        let discovery = forward.find("discovery_read").unwrap();
        let edit = forward.find("file-editing tool").unwrap();
        let follow_ups = forward.find(FOLLOW_UPS_HEADING).unwrap();
        assert!(discovery < edit && edit < follow_ups);
    }

    #[test]
    fn guidance_appends_once_after_existing_developer_text() {
        let tools = ["apply_patch", "subscribe_event"];
        let once = apply_tool_guidance(
            InstructionBundle {
                developer: Some("existing".to_string()),
                ..InstructionBundle::default()
            },
            tools,
            sanitize_tool_name,
        );
        let twice = apply_tool_guidance(once.clone(), tools, sanitize_tool_name);
        let developer = twice.developer.unwrap();
        assert!(developer.starts_with("existing\n\n"));
        assert_eq!(developer.matches(TOOL_GUIDANCE_HEADING).count(), 1);
        assert_eq!(developer.matches(FOLLOW_UPS_HEADING).count(), 1);
        assert_eq!(once.developer.unwrap(), developer);
    }

    #[test]
    fn host_text_with_the_same_headings_does_not_suppress_guidance() {
        let host = format!("{TOOL_GUIDANCE_HEADING}\n\nhost rules\n\n{FOLLOW_UPS_HEADING}\n\nhost");
        let developer = apply_tool_guidance(
            InstructionBundle {
                developer: Some(host.clone()),
                ..InstructionBundle::default()
            },
            ["apply_patch", "subscribe_event"],
            sanitize_tool_name,
        )
        .developer
        .unwrap();
        assert!(developer.starts_with(&host));
        assert!(developer.contains(&edit_guidance("`apply_patch`", 1)));
        assert!(developer.contains(&follow_ups_guidance(
            "subscribe_event",
            "cancel_event_subscription"
        )));
    }
}
