use anyhow::Context;
use serde::Deserialize;
use serde_json::Value;

use super::MAX_STANDBY_AFTER_SECONDS;

/// Supported Blaxel lifecycle expiration conditions. Every condition deletes
/// the sandbox when it becomes true.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExpirationPolicyType {
    /// Delete after the sandbox has not been used for the configured duration.
    TtlIdle,
    /// Delete after the configured duration from sandbox creation.
    TtlMaxAge,
}

impl ExpirationPolicyType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TtlIdle => "ttl-idle",
            Self::TtlMaxAge => "ttl-max-age",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum ExpirationPolicyAction {
    #[default]
    Delete,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpirationPolicyInput {
    #[serde(rename = "type")]
    kind: ExpirationPolicyType,
    value: String,
    #[serde(default, rename = "action")]
    _action: ExpirationPolicyAction,
}

/// A validated Blaxel sandbox expiration policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpirationPolicy {
    pub kind: ExpirationPolicyType,
    pub value: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct SandboxLifecycleInput {
    #[serde(default)]
    expiration_policies: Vec<ExpirationPolicyInput>,
}

/// Lifecycle policy managed by this runner. Absence means the runner leaves an
/// existing sandbox's lifecycle configuration unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SandboxLifecycle {
    pub expiration_policies: Vec<ExpirationPolicy>,
}

impl SandboxLifecycle {
    pub(crate) fn api_value(&self) -> Value {
        let policies: Vec<_> = self
            .expiration_policies
            .iter()
            .map(|policy| {
                serde_json::json!({
                    "action": "delete",
                    "type": policy.kind.as_str(),
                    "value": policy.value,
                })
            })
            .collect();
        serde_json::json!({ "expirationPolicies": policies })
    }

    pub(crate) fn config_value(&self) -> Value {
        let policies: Vec<_> = self
            .expiration_policies
            .iter()
            .map(|policy| {
                serde_json::json!({
                    "type": policy.kind.as_str(),
                    "value": policy.value,
                })
            })
            .collect();
        serde_json::json!({ "expiration_policies": policies })
    }
}

fn strict_optional_string(config: &Value, key: &str) -> anyhow::Result<Option<String>> {
    let Some(value) = config.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let value = value
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("blaxel runner `{key}` must be a duration string"))?
        .trim();
    anyhow::ensure!(!value.is_empty(), "blaxel runner `{key}` cannot be empty");
    Ok(Some(value.to_string()))
}

fn duration_seconds(value: &str, field: &str) -> anyhow::Result<u64> {
    let unit = value
        .chars()
        .last()
        .ok_or_else(|| anyhow::anyhow!("blaxel runner `{field}` cannot be empty"))?;
    let amount = &value[..value.len() - unit.len_utf8()];
    anyhow::ensure!(
        !amount.is_empty() && amount.bytes().all(|byte| byte.is_ascii_digit()),
        "blaxel runner `{field}` must be an integer duration using s, m, h, d, or w"
    );
    let amount = amount
        .parse::<u64>()
        .with_context(|| format!("parse blaxel runner `{field}` duration"))?;
    let multiplier = match unit {
        's' => 1,
        'm' => 60,
        'h' => 60 * 60,
        'd' => 24 * 60 * 60,
        'w' => 7 * 24 * 60 * 60,
        _ => anyhow::bail!(
            "blaxel runner `{field}` must be an integer duration using s, m, h, d, or w"
        ),
    };
    amount
        .checked_mul(multiplier)
        .ok_or_else(|| anyhow::anyhow!("blaxel runner `{field}` duration is too large"))
}

pub(super) fn parse_standby_after(config: &Value) -> anyhow::Result<Option<u64>> {
    let Some(value) = strict_optional_string(config, "standby_after")? else {
        return Ok(None);
    };
    let seconds = duration_seconds(&value, "standby_after")?;
    if seconds == 0 {
        return Ok(None);
    }
    anyhow::ensure!(
        seconds <= MAX_STANDBY_AFTER_SECONDS,
        "blaxel runner `standby_after` cannot exceed 24h"
    );
    Ok(Some(seconds))
}

pub(super) fn parse_lifecycle(config: &Value) -> anyhow::Result<Option<SandboxLifecycle>> {
    let Some(value) = config.get("lifecycle") else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let input: SandboxLifecycleInput = serde_json::from_value(value.clone())
        .context("parse blaxel runner `lifecycle` configuration")?;
    let mut expiration_policies = Vec::with_capacity(input.expiration_policies.len());
    for policy in input.expiration_policies {
        anyhow::ensure!(
            !expiration_policies
                .iter()
                .any(|existing: &ExpirationPolicy| existing.kind == policy.kind),
            "blaxel runner `lifecycle` contains duplicate `{}` policies",
            policy.kind.as_str()
        );
        let value = policy.value.trim();
        let seconds = duration_seconds(value, policy.kind.as_str())?;
        anyhow::ensure!(
            seconds > 0,
            "blaxel runner lifecycle `{}` duration must be positive",
            policy.kind.as_str()
        );
        expiration_policies.push(ExpirationPolicy {
            kind: policy.kind,
            value: value.to_string(),
        });
    }
    Ok(Some(SandboxLifecycle {
        expiration_policies,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{ExpirationPolicyType, parse_lifecycle, parse_standby_after};

    #[test]
    fn parses_standby_after_and_explicit_disable() {
        assert_eq!(
            parse_standby_after(&json!({ "standby_after": "5m" })).unwrap(),
            Some(300)
        );
        assert_eq!(
            parse_standby_after(&json!({ "standby_after": "300s" })).unwrap(),
            Some(300)
        );
        assert_eq!(
            parse_standby_after(&json!({ "standby_after": "0s" })).unwrap(),
            None
        );
    }

    #[test]
    fn standby_after_is_strict_and_bounded() {
        for invalid in [json!(300), json!("5 minutes"), json!("1.5h"), json!("25h")] {
            let error = parse_standby_after(&json!({ "standby_after": invalid })).unwrap_err();
            assert!(error.to_string().contains("standby_after"));
        }
    }

    #[test]
    fn parses_lifecycle_policy_and_emits_blaxel_shape() {
        let lifecycle = parse_lifecycle(&json!({
            "lifecycle": {
                "expiration_policies": [{ "type": "ttl-idle", "value": "7d" }]
            }
        }))
        .unwrap()
        .unwrap();

        assert_eq!(lifecycle.expiration_policies.len(), 1);
        assert_eq!(
            lifecycle.expiration_policies[0].kind,
            ExpirationPolicyType::TtlIdle
        );
        assert_eq!(
            lifecycle.api_value(),
            json!({
                "expirationPolicies": [{
                    "action": "delete",
                    "type": "ttl-idle",
                    "value": "7d"
                }]
            })
        );
        assert_eq!(
            lifecycle.config_value(),
            json!({
                "expiration_policies": [{ "type": "ttl-idle", "value": "7d" }]
            })
        );
    }

    #[test]
    fn lifecycle_rejects_unknown_keys_actions_and_duplicate_types() {
        let invalid = [
            json!({ "lifecycle": { "unknown": true } }),
            json!({
                "lifecycle": {
                    "expiration_policies": [{
                        "type": "ttl-idle",
                        "value": "7d",
                        "unknown": true
                    }]
                }
            }),
            json!({
                "lifecycle": {
                    "expiration_policies": [{
                        "type": "ttl-idle",
                        "value": "7d",
                        "action": "pause"
                    }]
                }
            }),
            json!({
                "lifecycle": {
                    "expiration_policies": [
                        { "type": "ttl-idle", "value": "7d" },
                        { "type": "ttl-idle", "value": "14d" }
                    ]
                }
            }),
        ];

        for config in invalid {
            assert!(parse_lifecycle(&config).is_err(), "accepted {config}");
        }
    }

    #[test]
    fn lifecycle_empty_policy_list_is_an_explicit_clear() {
        let lifecycle = parse_lifecycle(&json!({
            "lifecycle": { "expiration_policies": [] }
        }))
        .unwrap()
        .unwrap();
        assert_eq!(lifecycle.api_value(), json!({ "expirationPolicies": [] }));
        assert!(parse_lifecycle(&json!({})).unwrap().is_none());
    }
}
