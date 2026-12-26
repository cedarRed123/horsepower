//! Pure mapping tables taken from myHP's System Control code.

pub const BEST_PERFORMANCE: u128 = 0xded574b5_45a0_4f42_8737_46345c09c238;
pub const BEST_EFFICIENCY: u128 = 0x961cc777_2547_4f9d_8174_7d86181b8a7a;

/// (support flag bit, BIOS mode, name), in myHP's display order.
pub const MODES: [(u8, u8, &str); 7] = [
    (1, 5, "Smart sense"),
    (2, 1, "Balanced"),
    (4, 2, "Cool"),
    (5, 3, "Quiet"),
    (7, 6, "Quiet Enhanced"),
    (6, 4, "Power Saver"),
    (3, 0, "Performance"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    BestPerformance,
    Balanced,
    BestEfficiency,
    Other(u128),
}

impl Overlay {
    pub fn for_mode(mode: u8) -> Self {
        match mode {
            0 => Self::BestPerformance,
            4 => Self::BestEfficiency,
            _ => Self::Balanced,
        }
    }

    pub fn guid(self) -> u128 {
        match self {
            Self::BestPerformance => BEST_PERFORMANCE,
            Self::Balanced => 0,
            Self::BestEfficiency => BEST_EFFICIENCY,
            Self::Other(guid) => guid,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::BestPerformance => "Best performance",
            Self::Balanced => "Balanced",
            Self::BestEfficiency => "Best power efficiency",
            Self::Other(_) => "Other",
        }
    }
}

pub fn name(mode: u8) -> &'static str {
    MODES
        .iter()
        .find(|(_, code, _)| *code == mode)
        .map_or("Unknown", |(_, _, name)| name)
}

pub fn parse(profile: &str) -> Option<u8> {
    MODES
        .iter()
        .find(|(_, _, name)| name.eq_ignore_ascii_case(profile))
        .map(|(_, code, _)| *code)
}

/// Modes allowed by byte 6 of the BIOS platform data. Bit 0 gates the whole list.
pub fn supported(flags: u8) -> Vec<u8> {
    if flags & 1 == 0 {
        return Vec::new();
    }
    MODES
        .iter()
        .filter(|(bit, _, _)| flags & (1 << bit) != 0)
        .map(|(_, code, _)| *code)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_support_flags() {
        assert!(supported(0b1111_1110).is_empty());
        assert_eq!(supported(0b0100_1001), [4, 0]);
        assert_eq!(supported(0xFF), [5, 1, 2, 3, 6, 4, 0]);
    }

    #[test]
    fn maps_names_and_power_modes() {
        assert_eq!(parse("power saver"), Some(4));
        assert_eq!(parse("Turbo"), None);
        assert_eq!(name(6), "Quiet Enhanced");
        assert_eq!(name(99), "Unknown");
        assert_eq!(Overlay::for_mode(0), Overlay::BestPerformance);
        assert_eq!(Overlay::for_mode(4), Overlay::BestEfficiency);
        assert_eq!(Overlay::for_mode(2), Overlay::Balanced);
    }
}
