use roder_api::skills::{Skill, SkillExposure, SkillSource};

use crate::metadata::skill_from_markdown;

const VCS_SNAPSHOT_SKILL: &str = include_str!("../builtin/vcs-snapshot/SKILL.md");
const WEBWRIGHT_SKILL: &str = include_str!("../builtin/webwright/SKILL.md");
const CHROME_SKILL: &str = include_str!("../builtin/chrome/SKILL.md");
const RODER_CONFIG_SKILL: &str = include_str!("../builtin/roder-config/SKILL.md");

pub fn builtin_skills() -> Vec<Skill> {
    [
        ("vcs-snapshot", VCS_SNAPSHOT_SKILL),
        ("webwright", WEBWRIGHT_SKILL),
        ("chrome", CHROME_SKILL),
        ("roder-config", RODER_CONFIG_SKILL),
        (
            "flash-sandboxes",
            include_str!("../builtin/flash-sandboxes/SKILL.md"),
        ),
        ("flash-a2ui", include_str!("../builtin/flash-a2ui/SKILL.md")),
    ]
    .into_iter()
    .filter_map(|(name, text)| {
        skill_from_markdown(
            text,
            SkillSource::BuiltIn,
            format!("roder-builtin://{name}/SKILL.md"),
            SkillExposure::DirectOnly,
            None,
        )
        .ok()
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::skills::{SkillExposure, SkillSource};

    #[test]
    fn builtin_registry_loads_vcs_snapshot_skill_asset() {
        let skills = builtin_skills();

        assert_eq!(skills.len(), 6);
        let flash = skills
            .iter()
            .find(|s| s.descriptor.name == "flash-a2ui")
            .unwrap();
        assert_eq!(flash.descriptor.exposure, SkillExposure::DirectOnly);
        assert!(flash.body.contains("createSurface"));
        assert_eq!(skills[4].descriptor.name, "flash-sandboxes");
        assert_eq!(skills[4].descriptor.exposure, SkillExposure::Global);
        assert_eq!(skills[0].descriptor.name, "vcs-snapshot");
        assert_eq!(skills[0].descriptor.source, SkillSource::BuiltIn);
        assert_eq!(skills[0].descriptor.exposure, SkillExposure::DirectOnly);
        assert_eq!(
            skills[0].descriptor.canonical_path,
            "roder-builtin://vcs-snapshot/SKILL.md"
        );
        assert!(skills[0].body.contains("VCS status"));
        assert_eq!(skills[1].descriptor.name, "webwright");
        assert_eq!(skills[1].descriptor.source, SkillSource::BuiltIn);
        assert_eq!(skills[1].descriptor.exposure, SkillExposure::DirectOnly);
        assert_eq!(
            skills[1].descriptor.canonical_path,
            "roder-builtin://webwright/SKILL.md"
        );
        assert!(skills[1].body.contains("webwright.prepare_workspace"));
        assert_eq!(skills[2].descriptor.name, "chrome");
        assert_eq!(skills[2].descriptor.source, SkillSource::BuiltIn);
        assert_eq!(skills[2].descriptor.exposure, SkillExposure::DirectOnly);
        assert_eq!(
            skills[2].descriptor.canonical_path,
            "roder-builtin://chrome/SKILL.md"
        );
        assert!(skills[2].body.contains("untrusted"));
        assert_eq!(skills[3].descriptor.name, "roder-config");
        assert_eq!(skills[3].descriptor.source, SkillSource::BuiltIn);
        assert_eq!(skills[3].descriptor.exposure, SkillExposure::Global);
        assert_eq!(
            skills[3].descriptor.canonical_path,
            "roder-builtin://roder-config/SKILL.md"
        );
        assert!(skills[3].body.contains("mcpServers"));
        assert!(skills[3].body.contains("discovery/refresh"));
        assert!(skills[3].body.contains("window.roderDesktop.request"));
    }
}
