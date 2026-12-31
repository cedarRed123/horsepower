pub fn modern_state(flags: u32) -> Option<bool> {
    const HDR_SUPPORTED: u32 = 1 << 4;
    const HDR_USER_ENABLED: u32 = 1 << 5;
    (flags & HDR_SUPPORTED != 0).then_some(flags & HDR_USER_ENABLED != 0)
}

pub fn legacy_state(flags: u32) -> Option<bool> {
    (flags & 1 != 0).then_some(flags & 2 != 0)
}

#[cfg(test)]
mod tests {
    use super::{legacy_state, modern_state};

    #[test]
    fn hdr_supported_but_disabled_is_available() {
        assert_eq!(modern_state(0b0001_0000), Some(false));
        assert_eq!(legacy_state(0b01), Some(false));
    }

    #[test]
    fn hdr_user_enabled_does_not_require_active_advanced_color() {
        assert_eq!(modern_state(0b0011_0000), Some(true));
        assert_eq!(legacy_state(0b11), Some(true));
    }

    #[test]
    fn wide_color_only_or_no_capability_is_not_hdr_support() {
        assert_eq!(modern_state(0b1100_0011), None);
        assert_eq!(modern_state(0), None);
        assert_eq!(legacy_state(0), None);
    }
}
