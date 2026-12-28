//! README templates for the documentation test runner.

use prpl_constants::{PRPL_AUTHOR, PRPL_LICENSE, PRPL_WEBSITE};

/// Relative output path for the independently replayable quickstart.
pub const FIRST_PROJECT_PATH: &str = "docs/generated/first-project.md";

/// Distribute the editor skill alongside the tested developer reference.
pub const PROGRAMMING_SKILL: &str = "docs/skills/prpl-programming/SKILL.md";

/// Distribute the closed-loop human-agent authoring skill alongside the starter skill.
pub const AGENT_AUTHORING_SKILL: &str = "docs/skills/prpl-agent-authoring/SKILL.md";

/// Canonical PRPL source exercised by the executable agent authoring loop.
pub const AGENT_LOOP_SOURCE: &str = include_str!("../templates/readme/agent-verify.prpl");

/// Live command outputs captured by the executable agent authoring doc test.
#[derive(Debug, Clone, Copy)]
pub struct AgentLoopOutputs<'a> {
    /// Output of `prpl sig hello`.
    pub sig: &'a str,
    /// Output of `prpl fmt --check hello/verify.prpl`.
    pub fmt: &'a str,
    /// Output of `prpl check --json hello/verify.prpl`.
    pub check: &'a str,
    /// Output of `prpl test --vm --json hello/verify.prpl`.
    pub test: &'a str,
    /// Output of `prpl prove hello/verify.prpl`.
    pub prove: &'a str,
    /// Output of `prpl sec --json hello/verify.prpl`.
    pub sec: &'a str,
}

/// Keep the commands and captured results identical across starter guides.
pub fn programming_skill(quickstart: &str) -> String {
    format!(
        include_str!("../templates/readme/programming-skill.md.in"),
        quickstart = quickstart,
    )
}

/// Render the canonical AI-agent authoring skill from live executed CLI outputs.
#[must_use]
pub fn agent_authoring_skill(outputs: &AgentLoopOutputs<'_>) -> String {
    format!(
        include_str!("../templates/readme/agent-authoring-skill.md.in"),
        source = AGENT_LOOP_SOURCE.trim_end(),
        sig = outputs.sig.trim_end(),
        fmt = outputs.fmt.trim_end(),
        check = outputs.check.trim_end(),
        test = outputs.test.trim_end(),
        prove = outputs.prove.trim_end(),
        sec = outputs.sec.trim_end(),
    )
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
