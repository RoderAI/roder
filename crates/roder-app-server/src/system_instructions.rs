use roder_api::inference::InstructionBundle;

use crate::AppServer;

impl AppServer {
    /// Replace the harness system identity for turns served by this host.
    /// This is host configuration, never a client-controlled request field.
    /// Per-thread developer instructions and runtime overlays remain intact.
    pub fn with_system_instructions(mut self, instructions: impl Into<String>) -> Self {
        self.system_instructions = Some(instructions.into());
        self
    }

    pub(crate) fn turn_instructions(&self, supports_a2ui: bool) -> InstructionBundle {
        let mut instructions = roder_core::default_instructions();
        if let Some(system) = &self.system_instructions {
            instructions.system = Some(system.clone());
        }
        if supports_a2ui {
            let system = instructions.system.get_or_insert_default();
            if self.system_instructions.is_none() {
                *system = system.replacen("inside a terminal TUI", "inside Roder Flash", 1);
            }
            system.push_str("\n\nFor inline charts or interactive cards in Flash, load the flash-a2ui skill with `discovery.read` (item_id `skill:roder-builtin://flash-a2ui/SKILL.md`) unless already loaded.");
        }
        instructions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn flash_skill_hint_is_system_only_and_scoped_to_the_rendering_client() {
        let server = AppServer::new(Arc::new(roder_core::Runtime::fake().unwrap()));
        let flash = server.turn_instructions(true);
        let system = flash.system.unwrap();
        assert!(system.contains("skill:roder-builtin://flash-a2ui/SKILL.md"));
        assert!(!system.contains("terminal TUI"));
        assert!(!system.contains("createSurface"));
        assert!(flash.developer_context.is_none());
        assert!(flash.developer.is_none());
        assert!(
            !server
                .turn_instructions(false)
                .system
                .unwrap()
                .contains("flash-a2ui")
        );
        let hosted = server.with_system_instructions("Custom host");
        assert!(
            hosted
                .turn_instructions(true)
                .system
                .unwrap()
                .starts_with("Custom host")
        );
    }
}
