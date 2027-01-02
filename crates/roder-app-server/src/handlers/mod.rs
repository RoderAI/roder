use std::sync::OnceLock;

use crate::router::RpcRouter;

mod auth;
mod automations;
pub(crate) mod commands;
mod dynamic_workflows;
mod extensions;
mod mcp;
mod media_memory;
mod plan_review;
mod provider;
mod roadmap;
#[cfg(feature = "roder-cloud")]
mod roder_cloud_auth;
mod runners;
mod system;
mod tasks;
mod team;
mod thread;
mod thread_actions;
mod turn;
mod vcs;
mod web_search;
#[cfg(feature = "webwright")]
mod webwright;
mod workflows;
mod workspace;

pub(crate) fn default_router() -> &'static RpcRouter {
    static ROUTER: OnceLock<RpcRouter> = OnceLock::new();
    ROUTER.get_or_init(build_router)
}

pub(crate) fn build_router() -> RpcRouter {
    let mut router = RpcRouter::new();
    system::register(&mut router);
    runners::register(&mut router);
    provider::register(&mut router);
    auth::register(&mut router);
    thread::register(&mut router);
    thread_actions::register(&mut router);
    turn::register(&mut router);
    team::register(&mut router);
    workspace::register(&mut router);
    vcs::register(&mut router);
    plan_review::register(&mut router);
    roadmap::register(&mut router);
    tasks::register(&mut router);
    #[cfg(feature = "webwright")]
    webwright::register(&mut router);
    commands::register(&mut router);
    workflows::register(&mut router);
    mcp::register(&mut router);
    media_memory::register(&mut router);
    extensions::register(&mut router);
    automations::register(&mut router);
    router
}

#[cfg(test)]
mod tests {
    #[test]
    fn router_does_not_register_design_methods() {
        assert!(
            super::build_router()
                .registered_methods()
                .iter()
                .all(|method| !method.starts_with("design/"))
        );
    }
}
