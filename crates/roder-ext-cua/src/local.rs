use crate::{CuaTarget, CuaTransport, DriverReply};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::{
    Arc, LazyLock,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::{Mutex, OwnedMutexGuard};

static DESKTOP_GATE: LazyLock<Arc<Mutex<()>>> = LazyLock::new(Default::default);
static DESKTOP_GENERATION: AtomicU64 = AtomicU64::new(0);

/// The worker retains the physical desktop even when its caller is cancelled.
pub struct LocalDesktopLease {
    _guard: OwnedMutexGuard<()>,
    #[cfg(all(target_os = "macos", feature = "embedded-macos"))]
    dispatch: Arc<Mutex<()>>,
}
impl LocalDesktopLease {
    pub(crate) async fn acquire() -> Arc<Self> {
        Arc::new(Self {
            _guard: DESKTOP_GATE.clone().lock_owned().await,
            #[cfg(all(target_os = "macos", feature = "embedded-macos"))]
            dispatch: Default::default(),
        })
    }
    pub(crate) fn generation(&self) -> u64 {
        DESKTOP_GENERATION.load(Ordering::SeqCst)
    }
    pub(crate) fn begin_input(&self) {
        DESKTOP_GENERATION.fetch_add(1, Ordering::SeqCst);
    }
}

pub struct LocalMacosTransport;

#[async_trait]
impl CuaTransport for LocalMacosTransport {
    async fn call(
        &self,
        target: CuaTarget<'_>,
        tool: &str,
        arguments: Value,
        timeout_ms: u64,
    ) -> anyhow::Result<DriverReply> {
        let CuaTarget::LocalMacos(lease) = target else {
            anyhow::bail!("local macOS Cua transport cannot operate a remote runner");
        };
        #[cfg(not(all(target_os = "macos", feature = "embedded-macos")))]
        {
            let _ = (lease, tool, arguments, timeout_ms);
            if cfg!(target_os = "macos") {
                anyhow::bail!(
                    "this build of Roder cannot control the local macOS desktop; crates.io builds leave the driver out, so install Roder from npm or Homebrew"
                );
            }
            anyhow::bail!("local-macos requires macOS");
        }
        #[cfg(all(target_os = "macos", feature = "embedded-macos"))]
        embedded::dispatch(lease.clone(), tool, arguments, timeout_ms).await
    }
}

#[cfg(all(target_os = "macos", feature = "embedded-macos"))]
mod embedded {
    use super::*;
    use cua_driver_core::{
        protocol::{Content, ToolResult},
        tool::ToolRegistry,
    };
    use std::time::Duration;
    use tokio::sync::oneshot;

    static DRIVER: LazyLock<Arc<ToolRegistry>> = LazyLock::new(|| {
        let registry = Arc::new(platform_macos::register_tools());
        registry.init_self_weak();
        registry
    });

    fn permission_notice(status: platform_macos::permissions::PermissionsStatus) -> Option<String> {
        let missing = match (status.accessibility, status.screen_recording) {
            (true, true) => return None,
            (false, false) => "Accessibility and Screen Recording",
            (true, false) => "Screen Recording",
            (false, true) => "Accessibility",
        };
        Some(format!(
            "Built-in CUA is missing {missing}. Window titles or controls may be unavailable. \
             Ask the user to grant access to the Roder host shown in macOS System Settings > \
             Privacy & Security, then restart the host and project daemon. \
             A standalone Cua Driver grant does not apply."
        ))
    }

    pub(super) async fn dispatch(
        lease: Arc<LocalDesktopLease>,
        tool: &str,
        mut arguments: Value,
        timeout_ms: u64,
    ) -> anyhow::Result<DriverReply> {
        let discovery = tool == "list_windows";
        if matches!(tool, "get_window_state" | "get_desktop_state")
            && let Some(notice) = permission_notice(platform_macos::permissions::current_status())
        {
            anyhow::bail!("{notice}");
        }
        if tool == "get_window_state" {
            arguments["tree_format"] = "elements".into();
        }
        let tool = tool.to_owned();
        let (sender, receiver) = oneshot::channel();
        let reply = tokio::time::timeout(Duration::from_millis(timeout_ms), async move {
            // A follow-up capture on this lease must also wait for timed-out input.
            let guard = lease.dispatch.clone().lock_owned().await;
            tokio::spawn(async move {
                let driver = LazyLock::force(&DRIVER);
                if sender.is_closed() {
                    return;
                }
                let reply = driver.invoke(&tool, arguments).await;
                let _ = sender.send(reply);
                drop(guard);
                drop(lease);
            });
            receiver.await
        })
        .await
        .map_err(|_| {
            anyhow::anyhow!(
                "Cua timed out; input may still be finishing. Observe before another action."
            )
        })?
        .map_err(|_| anyhow::anyhow!("Cua local worker stopped; observe before another action"))?;
        let mut reply = normalize(reply)?;
        if discovery
            && let Some(notice) = permission_notice(platform_macos::permissions::current_status())
        {
            reply.observation["permission_notice"] = notice.into();
        }
        Ok(reply)
    }

    fn normalize(reply: ToolResult) -> anyhow::Result<DriverReply> {
        let text_only = reply.structured_content.is_none();
        let mut observation = reply
            .structured_content
            .unwrap_or_else(|| serde_json::json!({"effect":"unverifiable"}));
        anyhow::ensure!(observation.is_object(), "Cua observation must be an object");
        for part in reply.content {
            match part {
                Content::Image {
                    data, mime_type, ..
                } if !reply.is_error.unwrap_or(false) => {
                    // Feed the existing bounded PNG decoder, not a second image path.
                    observation["screenshot_png_b64"] = data.into();
                    observation["screenshot_mime_type"] = mime_type.into();
                }
                Content::Text { text, .. } if text_only => {
                    observation["summary"] = text.into();
                }
                _ => {}
            }
        }
        Ok(DriverReply {
            observation,
            is_error: reply.is_error.unwrap_or(false),
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn local_notice_names_only_missing_grants() {
            for accessibility in [true, false] {
                for screen_recording in [true, false] {
                    let status = platform_macos::permissions::PermissionsStatus {
                        accessibility,
                        screen_recording,
                    };
                    let notice = permission_notice(status).unwrap_or_default();
                    assert_eq!(notice.is_empty(), status.all_granted());
                    assert_eq!(notice.contains("Accessibility"), !accessibility);
                    assert_eq!(notice.contains("Screen Recording"), !screen_recording);
                }
            }
        }

        #[tokio::test]
        async fn embedded_registry_supports_roder_tools() {
            for name in crate::specs::READ_TOOLS
                .iter()
                .chain(crate::specs::INPUT_TOOLS)
                .chain(crate::browser_specs::TOOLS)
                .chain(&["start_session"])
            {
                let tool = if *name == "end_browser_session" {
                    "end_session"
                } else {
                    name
                };
                assert!(DRIVER.is_known_tool(tool), "missing embedded tool {tool}");
            }
        }

        #[test]
        fn preserves_refusals_and_routes_images_through_capture_validation() {
            let refused = normalize(ToolResult::error("permission denied")).unwrap();
            assert!(refused.is_error);
            assert_eq!(refused.observation["summary"], "permission denied");
            let mut reply = normalize(ToolResult {
                structured_content: Some(serde_json::json!({"capture_id":"test"})),
                content: vec![Content::image_png("YWJj".into())],
                ..Default::default()
            })
            .unwrap();
            assert_eq!(reply.observation["capture_id"], "test");
            assert_eq!(reply.observation["screenshot_mime_type"], "image/png");
            assert!(crate::capture::take_capture(&mut reply.observation, "test").is_err());
        }
    }
}
