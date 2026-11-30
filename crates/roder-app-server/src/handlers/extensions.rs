use roder_protocol::*;

use crate::router::RpcRouter;
use crate::server::AppServer;

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .no_params("extensions/list", |s| Box::pin(s.handle_extensions_list()))
        .typed("discovery/groups", |s, p| {
            Box::pin(s.handle_discovery_groups(p))
        })
        .typed("discovery/search", |s, p| {
            Box::pin(s.handle_discovery_search(p))
        })
        .typed("discovery/read", |s, p| {
            Box::pin(s.handle_discovery_read(p))
        })
        .no_params("discovery/refresh", |s| {
            Box::pin(s.handle_discovery_refresh())
        })
        .typed("discovery/promote", |s, p| {
            Box::pin(s.handle_discovery_promote(p))
        })
        .typed("discovery/promoted/list", |s, p| {
            Box::pin(s.handle_discovery_promoted_list(p))
        })
        .typed("discovery/promoted/clear", |s, p| {
            Box::pin(s.handle_discovery_promoted_clear(p))
        })
        .no_params("marketplaces/list", |s| {
            Box::pin(s.handle_marketplaces_list())
        })
        .typed("marketplaces/install_default", |s, p| {
            Box::pin(s.handle_marketplaces_install_default(p))
        })
        .typed("marketplaces/add", |s, p| {
            Box::pin(s.handle_marketplaces_add(p))
        })
        .typed("marketplaces/remove", |s, p| {
            Box::pin(s.handle_marketplaces_remove(p))
        })
        .typed("marketplaces/refresh", |s, p| {
            Box::pin(s.handle_marketplaces_refresh(p))
        })
        .typed("marketplaces/search", |s, p| {
            Box::pin(s.handle_marketplaces_search(p))
        })
        .typed("marketplaces/plugin", |s, p| {
            Box::pin(s.handle_marketplace_plugin(p))
        })
        .typed("plugins/preview_install", |s, p| {
            Box::pin(s.handle_plugins_preview_install(p))
        })
        .typed("plugins/install", |s, p| {
            Box::pin(s.handle_plugins_install(p))
        })
        .typed("plugins/install_all_variants", |s, p| {
            Box::pin(s.handle_plugins_install_all_variants(p))
        })
        .no_params("plugins/list_installed", |s| {
            Box::pin(s.handle_plugins_list_installed())
        })
        .typed("plugins/disable", |s, p| {
            Box::pin(s.handle_plugins_disable(p))
        })
        .typed("plugins/uninstall", |s, p| {
            Box::pin(s.handle_plugins_uninstall(p))
        })
        .no_params("packages/list", |s| Box::pin(s.handle_packages_list()))
        .typed("packages/install", |s, p| {
            Box::pin(s.handle_packages_install(p))
        })
        .typed("packages/remove", |s, p| {
            Box::pin(s.handle_packages_remove(p))
        })
        .typed("packages/update", |s, p| {
            Box::pin(s.handle_packages_update(p))
        })
        .no_params("packages/sync", |s| Box::pin(s.handle_packages_sync()))
        .typed("packages/set_enabled", |s, p| {
            Box::pin(s.handle_packages_set_enabled(p))
        })
        .typed("packages/approve_extensions", |s, p| {
            Box::pin(s.handle_packages_approve_extensions(p))
        })
        .typed("packages/set_filters", |s, p| {
            Box::pin(s.handle_packages_set_filters(p))
        })
        .no_params("chrome/status", |s| Box::pin(s.handle_chrome_status()))
        .typed("chrome/enable", |s, p| Box::pin(s.handle_chrome_enable(p)))
        .no_params("chrome/disable", |s| Box::pin(s.handle_chrome_disable()))
        .typed("chrome/setMode", |s, p| {
            Box::pin(s.handle_chrome_set_mode(p))
        })
        .no_params("chrome/reconnect", |s| {
            Box::pin(s.handle_chrome_reconnect())
        })
        .no_params("chrome/browsers/list", |s| {
            Box::pin(s.handle_chrome_browsers_list())
        })
        .no_params("chrome/tabs/list", |s| {
            Box::pin(s.handle_chrome_tabs_list())
        })
        .typed("chrome/tabs/activate", |s, p| {
            Box::pin(s.handle_chrome_tabs_activate(p))
        })
        .typed("chrome/tabs/navigate", |s, p| {
            Box::pin(s.handle_chrome_tabs_navigate(p))
        })
        .typed("chrome/tabs/open", |s, p| {
            Box::pin(s.handle_chrome_tabs_open(p))
        })
        .typed("chrome/tabs/close", |s, p| {
            Box::pin(s.handle_chrome_tabs_close(p))
        })
        .typed("chrome/tabs/group", |s, p| {
            Box::pin(s.handle_chrome_tabs_group(p))
        })
        .typed("chrome/page/getText", |s, p| {
            Box::pin(s.handle_chrome_page_get_text(p))
        })
        .typed("chrome/debug/attach", |s, p| {
            Box::pin(s.handle_chrome_debug_attach(p))
        })
        .typed("chrome/debug/detach", |s, p| {
            Box::pin(s.handle_chrome_debug_detach(p))
        })
        .typed("chrome/recording/start", |s, p| {
            Box::pin(s.handle_chrome_recording_start(p))
        })
        .typed("chrome/recording/stop", |s, p| {
            Box::pin(s.handle_chrome_recording_stop(p))
        })
        .typed("chrome/page/snapshot", |s, p| {
            Box::pin(s.handle_chrome_page_snapshot(p))
        })
        .typed("chrome/page/action", |s, p| {
            Box::pin(s.handle_chrome_page_action(p))
        })
        .typed("chrome/debug/console", |s, p| {
            Box::pin(s.handle_chrome_debug_console(p))
        })
        .typed("chrome/debug/network", |s, p| {
            Box::pin(s.handle_chrome_debug_network(p))
        })
        .typed("chrome/permissions/list", |s, p| {
            Box::pin(s.handle_chrome_permissions_list(p))
        })
        .typed("chrome/permissions/update", |s, p| {
            Box::pin(s.handle_chrome_permissions_update(p))
        });
}

impl AppServer {
    async fn handle_extensions_list(&self) -> Result<serde_json::Value, JsonRpcError> {
        Ok(serde_json::to_value(ExtensionsListResult {
            extensions: self.runtime.registry().manifests.clone(),
            capability_statuses: self.runtime.registry().capability_statuses.clone(),
        })
        .unwrap())
    }
}
