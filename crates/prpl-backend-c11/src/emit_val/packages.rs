//! Select the package that owns each allocation in a linked program.
use super::{ValEmitter, escape_c_str};
use std::fmt::Write as _;

impl ValEmitter<'_> {
    pub(crate) fn package_index(&self, name: &str) -> Option<usize> {
        let plan = self.module.build_meta.memory.as_ref()?;
        let base = name.split('$').next().unwrap_or(name);
        Some(plan.functions.get(base).copied().unwrap_or_default())
    }

    pub(super) fn emit_packages(&self, out: &mut String) {
        let Some(plan) = &self.module.build_meta.memory else {
            return;
        };
        out.push_str("#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)\n");
        out.push_str("#undef PRPL_MEM_ENGINE_TREE\n#undef PRPL_MEM_ENGINE_SLAB\n#undef PRPL_MEM_ENGINE_HEAP\n");
        let _ = writeln!(out, "#define PRPL_PACKAGE_COUNT {}", plan.packages.len());
        if let Some(budget) = plan.budget {
            let _ = writeln!(
                out,
                "#ifndef PRPL_PACKAGE_BUDGET\n#define PRPL_PACKAGE_BUDGET {budget}LL\n#endif"
            );
        }
        let fixed = plan
            .budget
            .unwrap_or(prpl_constants::memory::DEFAULT_BUDGET);
        let _ = writeln!(out, "#define PRPL_PACKAGE_FIXED_BYTES {fixed}ULL");
        out.push_str(
            "enum prpl_package_engine { PRPL_P_TREE, PRPL_P_SLAB, PRPL_P_FIXED, PRPL_P_HEAP };\n",
        );
        out.push_str("static const enum prpl_package_engine prpl_engine[] = {\n");
        for (_, engine) in &plan.packages {
            out.push_str(match engine.as_str() {
                "slab" => "PRPL_P_SLAB,\n",
                "fixed_slab" => "PRPL_P_FIXED,\n",
                "heap" => "PRPL_P_HEAP,\n",
                _ => "PRPL_P_TREE,\n",
            });
        }
        out.push_str(
            "};\n#ifdef PRPL_PROFILE_SLOTS\nstatic const char *const prpl_package_names[] = {\n",
        );
        for (name, _) in &plan.packages {
            let _ = writeln!(out, "\"{}\",", escape_c_str(name));
        }
        out.push_str("};\n#endif\n#endif\n");
    }
}
