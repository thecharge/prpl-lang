//! README templates for the documentation test runner.

use prpl_constants::{PRPL_AUTHOR, PRPL_LICENSE, PRPL_WEBSITE};

/// Relative output path for the independently replayable quickstart.
pub const FIRST_PROJECT_PATH: &str = "docs/generated/first-project.md";

/// Distribute the editor skill alongside the tested developer reference.
pub const PROGRAMMING_SKILL: &str = "docs/skills/prpl-programming/SKILL.md";

/// Distribute the closed-loop human-agent authoring skill alongside the starter skill.
pub const AGENT_AUTHORING_SKILL: &str = "docs/skills/prpl-agent-authoring/SKILL.md";

/// Keep the commands and captured results identical across starter guides.
pub fn programming_skill(quickstart: &str) -> String {
    format!(
        include_str!("../templates/readme/programming-skill.md.in"),
        quickstart = quickstart,
    )
}

/// Render the canonical AI-agent authoring skill for PRPL packages.
#[must_use]
pub fn agent_authoring_skill() -> String {
    include_str!("../templates/readme/agent-authoring-skill.md.in").to_owned()
}

/// Render checked output beside the source files used to produce it.
pub fn first_project(
    greeting: &str,
    test_result: &str,
    implementation: &str,
    unit_test: &str,
) -> String {
    format!(
        include_str!("../templates/readme/first-project.md.in"),
        greeting = greeting.trim_end(),
        test_result = test_result,
        implementation = implementation.trim_end(),
        unit_test = unit_test.trim_end(),
    )
}

/// Assemble the project README from verified examples and package metadata.
pub fn page(quickstart: &str, recipes: &str) -> String {
    format!(
        include_str!("../templates/readme/README.md.in"),
        version = env!("CARGO_PKG_VERSION"),
        author = PRPL_AUTHOR,
        website = PRPL_WEBSITE,
        license = PRPL_LICENSE,
        quickstart = quickstart,
        recipes = recipes,
    )
}
