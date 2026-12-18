//! Keep format templates in the diagnostics crate while Rust checks each caller's arguments.

macro_rules! define_templates {
    ($catalog:ident, $description:literal; $($name:ident => $template:literal),+ $(,)?) => {
        #[doc = $description]
        #[macro_export]
        macro_rules! $catalog {
            $(($name) => { $template };)+
        }
    };
}
