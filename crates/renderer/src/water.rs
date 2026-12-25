#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WaterQuality {
    Low,
    Medium,
    High,
    Ultra,
    #[default]
    Cinematic,
}

impl WaterQuality {
    pub const ALL: [WaterQuality; 5] = [
        WaterQuality::Low,
        WaterQuality::Medium,
        WaterQuality::High,
        WaterQuality::Ultra,
        WaterQuality::Cinematic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WaterQuality::Low => "low",
            WaterQuality::Medium => "medium",
            WaterQuality::High => "high",
            WaterQuality::Ultra => "ultra",
            WaterQuality::Cinematic => "cinematic",
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            WaterQuality::Low => "Low",
            WaterQuality::Medium => "Medium",
            WaterQuality::High => "High",
            WaterQuality::Ultra => "Ultra",
            WaterQuality::Cinematic => "Cinematic",
        }
    }

    pub fn from_label(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "low" => Some(WaterQuality::Low),
            "medium" => Some(WaterQuality::Medium),
            "high" => Some(WaterQuality::High),
            "ultra" => Some(WaterQuality::Ultra),
            "cinematic" => Some(WaterQuality::Cinematic),
            _ => None,
        }
    }

    pub fn params(self) -> WaterParams {
        let (reflections, wave_intensity, surface_detail, foam) = match self {
            WaterQuality::Low => (0.0, 0.6, 0.55, 0.6),
            WaterQuality::Medium => (0.35, 0.8, 0.75, 0.8),
            WaterQuality::High => (0.5, 0.9, 0.9, 1.0),
            WaterQuality::Ultra => (0.75, 1.0, 1.0, 1.0),
            WaterQuality::Cinematic => (1.0, 1.0, 1.0, 1.0),
        };
        WaterParams {
            quality: self,
            reflections,
            wave_intensity,
            surface_detail,
            foam,
        }
    }
}

pub const AUTO_WARMUP_FRAMES: u32 = 180;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterParams {
    pub quality: WaterQuality,
    pub reflections: f32,
    pub wave_intensity: f32,
    pub surface_detail: f32,
    pub foam: f32,
}

impl Default for WaterParams {
    fn default() -> Self {
        WaterQuality::default().params()
    }
}

impl WaterParams {
    pub fn sanitized(mut self) -> Self {
        self.reflections = self.reflections.clamp(0.0, 1.0);
        self.wave_intensity = self.wave_intensity.clamp(0.0, 2.0);
        self.surface_detail = self.surface_detail.clamp(0.0, 2.0);
        self.foam = self.foam.clamp(0.0, 1.5);
        self
    }

    pub(crate) fn uniform(self) -> [f32; 4] {
        let clean = self.sanitized();
        [
            clean.wave_intensity,
            clean.surface_detail,
            clean.foam,
            clean.reflections,
        ]
    }
}

pub fn auto_preset_for_p95(frame_ms: f32, current: WaterQuality) -> WaterQuality {
    let index = WaterQuality::ALL
        .iter()
        .position(|value| *value == current)
        .unwrap_or(4);
    if frame_ms > 16.7 && index > 0 {
        WaterQuality::ALL[index - 1]
    } else if frame_ms < 11.0 && index < WaterQuality::ALL.len() - 1 {
        WaterQuality::ALL[index + 1]
    } else {
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_ordered_and_values_stay_in_range() {
        let params: Vec<WaterParams> = WaterQuality::ALL.iter().map(|q| q.params()).collect();
        for pair in params.windows(2) {
            assert!(pair[0].reflections < pair[1].reflections);
            assert!(pair[0].wave_intensity <= pair[1].wave_intensity);
            assert!(pair[0].surface_detail <= pair[1].surface_detail);
        }
        for quality in WaterQuality::ALL {
            assert_eq!(WaterQuality::from_label(quality.label()), Some(quality));
        }
        assert!(WaterQuality::from_label("custom").is_none());
        let wild = WaterParams {
            reflections: 5.0,
            wave_intensity: -1.0,
            surface_detail: 9.0,
            foam: 4.0,
            ..WaterParams::default()
        };
        assert_eq!(wild.uniform(), [0.0, 2.0, 1.5, 1.0]);
    }

    #[test]
    fn auto_preset_steps_at_budget() {
        let step = |ms, from| auto_preset_for_p95(ms, from);
        assert_eq!(step(22.0, WaterQuality::Ultra), WaterQuality::High);
        assert_eq!(step(22.0, WaterQuality::Low), WaterQuality::Low);
        assert_eq!(step(9.0, WaterQuality::High), WaterQuality::Ultra);
        assert_eq!(step(14.0, WaterQuality::High), WaterQuality::High);
    }
}
