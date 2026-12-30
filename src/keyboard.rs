use smithay::input::keyboard::XkbConfig;
use xkbcommon::xkb;

pub const RULES: &str = "evdev";
pub const FALLBACK_RULES: &str = "base";
pub const MODEL: &str = "pc105";
pub const LAYOUT: &str = "us";
pub const VARIANT: &str = "";

pub fn configured() -> XkbConfig<'static> {
    XkbConfig {
        rules: RULES,
        model: MODEL,
        layout: LAYOUT,
        variant: VARIANT,
        options: None,
    }
}

pub fn fallback() -> XkbConfig<'static> {
    XkbConfig {
        rules: FALLBACK_RULES,
        model: MODEL,
        layout: LAYOUT,
        variant: VARIANT,
        options: None,
    }
}

pub fn describe(config: &XkbConfig) -> Vec<(&'static str, String)> {
    vec![
        ("rules", config.rules.to_string()),
        ("model", config.model.to_string()),
        ("layout", config.layout.to_string()),
        ("variant", config.variant.to_string()),
    ]
}

pub fn compiles(config: &XkbConfig) -> bool {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    xkb::Keymap::new_from_names(
        &context,
        config.rules,
        config.model,
        config.layout,
        config.variant,
        config.options.clone(),
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
    .is_some()
}

pub fn serialize(config: &XkbConfig) -> Option<String> {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let keymap = xkb::Keymap::new_from_names(
        &context,
        config.rules,
        config.model,
        config.layout,
        config.variant,
        config.options.clone(),
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )?;
    Some(keymap.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_and_fallback_rmlvo_roundtrip() {
        for config in [configured(), fallback()] {
            assert!(compiles(&config), "rules {} must compile", config.rules);
            let text = serialize(&config).expect("keymap serializes");
            let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
            let reparsed = xkb::Keymap::new_from_string(
                &context,
                text,
                xkb::KEYMAP_FORMAT_TEXT_V1,
                xkb::KEYMAP_COMPILE_NO_FLAGS,
            );
            assert!(
                reparsed.is_some(),
                "the serialized keymap must reparse for rules {}",
                config.rules
            );
        }
    }

    #[test]
    fn describe_lists_rmlvo_names() {
        let fields = describe(&configured());
        let names: Vec<&str> = fields.iter().map(|field| field.0).collect();
        assert_eq!(names, vec!["rules", "model", "layout", "variant"]);
    }

}
