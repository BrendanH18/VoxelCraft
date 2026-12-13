//! Enhanced controls are independent of the Classic/Enhanced switch. A
//! temporary switch to Classic or a hardware limit must not erase a choice.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    Off,
    #[default]
    Medium,
    High,
}

impl Quality {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn caption(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Medium,
            Self::Medium => Self::High,
            Self::High => Self::Off,
        }
    }
}
