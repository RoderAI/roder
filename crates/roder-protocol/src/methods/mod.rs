use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppServerMethodSpec {
    pub method: &'static str,
    pub params_type: String,
    pub result_type: String,
    pub stability: AppServerMethodStability,
    pub feature_group: &'static str,
    pub idempotency: AppServerIdempotency,
    pub side_effect: AppServerSideEffect,
    #[serde(default, skip_serializing_if = "<[_]>::is_empty")]
    pub notifications: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppServerMethodStability {
    Stable,
    Experimental,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppServerIdempotency {
    Idempotent,
    NonIdempotent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppServerSideEffect {
    ReadOnly,
    LocalState,
    ExternalProcess,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppServerMethodManifest {
    pub schema_version: u32,
    pub unknown_methods_allowed: bool,
    pub methods: Vec<AppServerMethodSpec>,
}

/// Typed JSON-RPC method contract binding a wire method name and metadata to
/// its request params and result payload types.
pub trait RpcMethod {
    const NAME: &'static str;
    const FEATURE_GROUP: &'static str;
    const STABILITY: AppServerMethodStability = AppServerMethodStability::Stable;
    const IDEMPOTENCY: AppServerIdempotency;
    const SIDE_EFFECT: AppServerSideEffect;
    const NOTIFICATIONS: &'static [&'static str] = &[];
    type Params;
    type Result;

    fn spec() -> AppServerMethodSpec {
        AppServerMethodSpec {
            method: Self::NAME,
            params_type: method_type_name(Self::NAME, "Params"),
            result_type: method_type_name(Self::NAME, "Result"),
            stability: Self::STABILITY,
            feature_group: Self::FEATURE_GROUP,
            idempotency: Self::IDEMPOTENCY,
            side_effect: Self::SIDE_EFFECT,
            notifications: Self::NOTIFICATIONS,
        }
    }
}

/// Declares a zero-sized marker type implementing [`RpcMethod`].
#[macro_export]
macro_rules! define_rpc_method {
    (
        $vis:vis struct $ty:ident {
            name: $name:literal,
            group: $group:literal,
            effect: $effect:ident,
            idempotency: $idem:ident,
            params: $params:ty,
            result: $result:ty $(,)?
        }
    ) => {
        $vis struct $ty;

        impl $crate::methods::RpcMethod for $ty {
            const NAME: &'static str = $name;
            const FEATURE_GROUP: &'static str = $group;
            const IDEMPOTENCY: $crate::methods::AppServerIdempotency =
                $crate::methods::AppServerIdempotency::$idem;
            const SIDE_EFFECT: $crate::methods::AppServerSideEffect =
                $crate::methods::AppServerSideEffect::$effect;
            type Params = $params;
            type Result = $result;
        }
    };
    (
        $vis:vis struct $ty:ident {
            name: $name:literal,
            group: $group:literal,
            effect: $effect:ident,
            idempotency: $idem:ident,
            notifications: [$($notification:literal),* $(,)?],
            params: $params:ty,
            result: $result:ty $(,)?
        }
    ) => {
        $vis struct $ty;

        impl $crate::methods::RpcMethod for $ty {
            const NAME: &'static str = $name;
            const FEATURE_GROUP: &'static str = $group;
            const IDEMPOTENCY: $crate::methods::AppServerIdempotency =
                $crate::methods::AppServerIdempotency::$idem;
            const SIDE_EFFECT: $crate::methods::AppServerSideEffect =
                $crate::methods::AppServerSideEffect::$effect;
            const NOTIFICATIONS: &'static [&'static str] = &[$($notification),*];
            type Params = $params;
            type Result = $result;
        }
    };
}

macro_rules! method_specs {
    (
        $(
            $group:literal => {
                $(
                    $method:literal => ($effect:ident, $idem:ident $(, [$($notification:literal),+ $(,)?])?)
                ),+ $(,)?
            }
        ),+ $(,)?
    ) => {
        [
            $(
                $(
                    AppServerMethodSpecSeed {
                        method: $method,
                        stability: AppServerMethodStability::Stable,
                        feature_group: $group,
                        idempotency: AppServerIdempotency::$idem,
                        side_effect: AppServerSideEffect::$effect,
                        notifications: &[$($($notification),+)?],
                    },
                )+
            )+
        ]
    };
}

pub(super) use method_specs;

mod catalog_core;
mod catalog_features;
#[cfg(test)]
mod tests;

pub const APP_SERVER_METHOD_MANIFEST_VERSION: u32 = 1;

pub fn app_server_method_manifest() -> AppServerMethodManifest {
    AppServerMethodManifest {
        schema_version: APP_SERVER_METHOD_MANIFEST_VERSION,
        unknown_methods_allowed: true,
        methods: app_server_method_specs(),
    }
}

pub fn app_server_method_specs() -> Vec<AppServerMethodSpec> {
    let mut specs: Vec<AppServerMethodSpec> = catalog_core::CORE_METHOD_SPECS
        .iter()
        .chain(catalog_features::FEATURE_METHOD_SPECS.iter())
        .map(|seed| AppServerMethodSpec {
            method: seed.method,
            params_type: method_type_name(seed.method, "Params"),
            result_type: method_type_name(seed.method, "Result"),
            stability: seed.stability,
            feature_group: seed.feature_group,
            idempotency: seed.idempotency,
            side_effect: seed.side_effect,
            notifications: seed.notifications,
        })
        .collect();
    specs.sort_unstable_by_key(|spec| spec.method);
    specs
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct AppServerMethodSpecSeed {
    pub(super) method: &'static str,
    pub(super) stability: AppServerMethodStability,
    pub(super) feature_group: &'static str,
    pub(super) idempotency: AppServerIdempotency,
    pub(super) side_effect: AppServerSideEffect,
    pub(super) notifications: &'static [&'static str],
}

fn method_type_name(method: &str, suffix: &str) -> String {
    if let Some(name) = explicit_method_type_name(method, suffix) {
        return name.to_string();
    }
    let mut name = String::new();
    let mut capitalize_next = true;
    for ch in method.chars() {
        if ch.is_ascii_alphanumeric() {
            if capitalize_next {
                name.push(ch.to_ascii_uppercase());
                capitalize_next = false;
            } else {
                name.push(ch);
            }
        } else {
            capitalize_next = true;
        }
    }
    name.push_str(suffix);
    name
}

fn explicit_method_type_name(method: &str, suffix: &str) -> Option<&'static str> {
    match (method, suffix) {
        ("vcs/status", "Params") | ("vcs/lines/list", "Params") => Some("VcsWorkspaceParams"),
        ("vcs/status", "Result") => Some("VcsStatus"),
        ("vcs/changes/read", "Result") => Some("VcsChangedContentPage"),
        ("vcs/lines/list", "Result") => Some("Vec<VcsLineOfWork>"),
        ("vcs/lines/switch", "Params") => Some("VcsLineSwitchParams"),
        ("vcs/lines/switch", "Result")
        | ("vcs/restore", "Result")
        | ("vcs/select", "Result")
        | ("vcs/sync", "Result") => Some("VcsOperationResult"),
        ("vcs/select", "Params") => Some("VcsSelectionParams"),
        ("vcs/snapshot/create", "Result") => Some("VcsSnapshot"),
        _ => None,
    }
}
