//! README templates for the documentation test runner.

use prpl_constants::{PRPL_AUTHOR, PRPL_LICENSE, PRPL_WEBSITE};

/// Relative output path for the independently replayable quickstart.
pub const FIRST_PROJECT_PATH: &str = "docs/generated/first-project.md";

/// Distribute the editor skill alongside the tested developer reference.
pub const PROGRAMMING_SKILL: &str = "docs/skills/prpl-programming/SKILL.md";

/// Distribute the closed-loop human-agent authoring skill alongside the starter skill.
pub const AGENT_AUTHORING_SKILL: &str = "docs/skills/prpl-agent-authoring/SKILL.md";

/// Distribute the live-verified agent check/test/prove/sec loop skill.
pub const AGENT_VERIFY_LOOP_SKILL: &str = "docs/skills/prpl-agent-verify-loop/SKILL.md";

/// Dynamically generated standard-library catalog skill.
pub const STDLIB_SKILL: &str = "docs/skills/prpl-stdlib/SKILL.md";

/// Modular domain and target-backend skills generated alongside the starter skill.
pub const DOMAIN_SKILLS: &[(&str, &str)] = &[
    (
        "docs/skills/prpl-syntax-types/SKILL.md",
        include_str!("../templates/readme/skills/prpl-syntax-types.md.in"),
    ),
    (
        "docs/skills/prpl-testing/SKILL.md",
        include_str!("../templates/readme/skills/prpl-testing.md.in"),
    ),
    (
        "docs/skills/prpl-pipes-and-data/SKILL.md",
        include_str!("../templates/readme/skills/prpl-pipes-and-data.md.in"),
    ),
    (
        "docs/skills/prpl-concurrency-async/SKILL.md",
        include_str!("../templates/readme/skills/prpl-concurrency-async.md.in"),
    ),
    (
        "docs/skills/prpl-distributed-cluster/SKILL.md",
        include_str!("../templates/readme/skills/prpl-distributed-cluster.md.in"),
    ),
    (
        "docs/skills/prpl-verification-security/SKILL.md",
        include_str!("../templates/readme/skills/prpl-verification-security.md.in"),
    ),
    (
        "docs/skills/prpl-decorators/SKILL.md",
        include_str!("../templates/readme/skills/prpl-decorators.md.in"),
    ),
    (
        "docs/skills/prpl-http-apis/SKILL.md",
        include_str!("../templates/readme/skills/prpl-http-apis.md.in"),
    ),
    (
        "docs/skills/prpl-ffi-interop/SKILL.md",
        include_str!("../templates/readme/skills/prpl-ffi-interop.md.in"),
    ),
    (
        "docs/skills/prpl-packages-config/SKILL.md",
        include_str!("../templates/readme/skills/prpl-packages-config.md.in"),
    ),
    (
        "docs/skills/prpl-cli-tooling/SKILL.md",
        include_str!("../templates/readme/skills/prpl-cli-tooling.md.in"),
    ),
    (
        "docs/skills/prpl-design-ui/SKILL.md",
        include_str!("../templates/readme/skills/prpl-design-ui.md.in"),
    ),
    (
        "docs/skills/prpl-graph/SKILL.md",
        include_str!("../templates/readme/skills/prpl-graph.md.in"),
    ),
    (
        "docs/skills/prpl-cpu-native/SKILL.md",
        include_str!("../templates/readme/skills/prpl-cpu-native.md.in"),
    ),
    (
        "docs/skills/prpl-gpu/SKILL.md",
        include_str!("../templates/readme/skills/prpl-gpu.md.in"),
    ),
    (
        "docs/skills/prpl-wasm/SKILL.md",
        include_str!("../templates/readme/skills/prpl-wasm.md.in"),
    ),
    (
        "docs/skills/prpl-embedded-mcu/SKILL.md",
        include_str!("../templates/readme/skills/prpl-embedded-mcu.md.in"),
    ),
];

/// Render the live `std/*` catalog skill from the compiler's module inventory.
#[must_use]
pub fn stdlib_skill(module_count: usize, modules_markdown: &str) -> String {
    format!(
        include_str!("../templates/readme/skills/prpl-stdlib.md.in"),
        count = module_count,
        modules = modules_markdown.trim_end(),
    )
}

/// Render a static modular domain skill as-is.
#[must_use]
pub fn render_domain_skill(template: &str) -> String {
    template.to_owned()
}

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
        sig = outputs.sig.trim_end(),
    )
}

/// Render the live-verified agent check/test/prove/sec loop skill.
#[must_use]
pub fn agent_verify_loop_skill(outputs: &AgentLoopOutputs<'_>) -> String {
    format!(
        include_str!("../templates/readme/agent-verify-loop-skill.md.in"),
        source = AGENT_LOOP_SOURCE.trim_end(),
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

/// Assemble the project README from verified examples, live repo footprint, and package metadata.
pub fn page(quickstart: &str, recipes: &str, footprint: &str) -> String {
    format!(
        include_str!("../templates/readme/README.md.in"),
        version = env!("CARGO_PKG_VERSION"),
        author = PRPL_AUTHOR,
        website = PRPL_WEBSITE,
        license = PRPL_LICENSE,
        quickstart = quickstart,
        recipes = recipes,
        footprint = footprint,
    )
}
