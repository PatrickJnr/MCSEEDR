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
        let (reflection_steps, reflection_rays, refraction_taps, wave_layers, wave_intensity) =
            match self {
                WaterQuality::Low => (10.0, 1.0, 1.0, 4.0, 0.62),
                WaterQuality::Medium => (18.0, 1.0, 1.0, 5.0, 0.78),
                WaterQuality::High => (28.0, 2.0, 2.0, 6.0, 0.9),
                WaterQuality::Ultra => (44.0, 2.0, 3.0, 7.0, 0.97),
                WaterQuality::Cinematic => (64.0, 3.0, 4.0, 8.0, 1.0),
            };
        let (surface_detail, foam, subsurface, distance, roughness) = match self {
            WaterQuality::Low => (0.35, 0.55, 0.35, 0.65, 0.09),
            WaterQuality::Medium => (0.55, 0.78, 0.55, 0.78, 0.075),
            WaterQuality::High => (0.75, 1.0, 0.75, 0.9, 0.06),
            WaterQuality::Ultra => (0.9, 1.0, 0.9, 0.96, 0.05),
            WaterQuality::Cinematic => (1.0, 1.0, 1.0, 1.0, 0.045),
        };
        WaterParams {
            quality: self,
            reflection_steps,
            reflection_rays,
            refraction_taps,
            wave_layers,
            wave_intensity,
            surface_detail,
            foam,
            subsurface,
            distance,
            roughness,
        }
    }
}

pub const AUTO_WARMUP_FRAMES: u32 = 180;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterParams {
    pub quality: WaterQuality,
    pub reflection_steps: f32,
    pub reflection_rays: f32,
    pub refraction_taps: f32,
    pub wave_layers: f32,
    pub wave_intensity: f32,
    pub surface_detail: f32,
    pub foam: f32,
    pub subsurface: f32,
    pub distance: f32,
    pub roughness: f32,
}

impl Default for WaterParams {
    fn default() -> Self {
        WaterQuality::Cinematic.params()
    }
}

impl WaterParams {
    pub fn sanitized(mut self) -> Self {
        self.reflection_steps = self.reflection_steps.clamp(6.0, 96.0);
        self.reflection_rays = self.reflection_rays.clamp(1.0, 4.0);
        self.refraction_taps = self.refraction_taps.clamp(1.0, 4.0);
        self.wave_layers = self.wave_layers.clamp(4.0, 8.0);
        self.wave_intensity = self.wave_intensity.clamp(0.0, 1.5);
        self.surface_detail = self.surface_detail.clamp(0.0, 1.5);
        self.foam = self.foam.clamp(0.0, 1.5);
        self.subsurface = self.subsurface.clamp(0.0, 1.0);
        self.distance = self.distance.clamp(0.25, 1.0);
        self.roughness = self.roughness.clamp(0.02, 0.35);
        self
    }

    pub fn vectors(
        self,
        time: f32,
        animate: bool,
        weather: bool,
    ) -> ([f32; 4], [f32; 4], [f32; 4]) {
        let clock = if animate { time } else { 0.0 };
        let intensity = self.wave_intensity * if weather { 1.15 } else { 1.0 };
        (
            [clock, 0.65, intensity, self.distance],
            [
                self.wave_layers,
                self.surface_detail,
                self.foam,
                self.subsurface,
            ],
            [
                self.roughness,
                self.reflection_steps,
                self.reflection_rays,
                self.refraction_taps,
            ],
        )
    }
}

#[allow(clippy::too_many_arguments)]
pub fn water_params_from_fields(
    quality: WaterQuality,
    reflection_steps: f32,
    reflection_rays: f32,
    refraction_taps: f32,
    wave_layers: f32,
    wave_intensity: f32,
    surface_detail: f32,
    foam: f32,
    subsurface: f32,
    distance: f32,
    roughness: f32,
) -> WaterParams {
    WaterParams {
        quality,
        reflection_steps,
        reflection_rays,
        refraction_taps,
        wave_layers,
        wave_intensity,
        surface_detail,
        foam,
        subsurface,
        distance,
        roughness,
    }
    .sanitized()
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

pub const WATER_COMMON: &str = r#"
fn water_hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(127.1, 311.7));
    return fract(sin(dot(q, vec2<f32>(269.5, 183.3))) * 43758.5453);
}

fn water_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = water_hash(i);
    let b = water_hash(i + vec2<f32>(1.0, 0.0));
    let c = water_hash(i + vec2<f32>(0.0, 1.0));
    let d = water_hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn water_noise_grad(p: vec2<f32>) -> vec2<f32> {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let a = water_hash(i);
    let b = water_hash(i + vec2<f32>(1.0, 0.0));
    let c = water_hash(i + vec2<f32>(0.0, 1.0));
    let d = water_hash(i + vec2<f32>(1.0, 1.0));
    let gx = mix(b - a, d - c, u.y) * du.x;
    let gy = mix(c - a, d - b, u.x) * du.y;
    return vec2<f32>(gx, gy);
}

fn water_fbm(p: vec2<f32>, octaves: i32) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var q = p;
    let count = clamp(octaves, 1, 5);
    for (var i = 0; i < 5; i = i + 1) {
        if (i >= count) {
            break;
        }
        sum = sum + water_noise(q) * amp;
        q = q * 2.03 + vec2<f32>(17.1, 9.2);
        amp = amp * 0.5;
    }
    return sum;
}

fn water_fbm_grad(p: vec2<f32>, octaves: i32) -> vec2<f32> {
    var sum = vec2<f32>(0.0);
    var amp = 0.5;
    var q = p;
    var weight = 1.0;
    let count = clamp(octaves, 1, 4);
    for (var i = 0; i < 4; i = i + 1) {
        if (i >= count) {
            break;
        }
        sum = sum + water_noise_grad(q) * amp * weight;
        q = q * 2.03 + vec2<f32>(17.1, 9.2);
        amp = amp * 0.5;
        weight = weight * 2.03;
    }
    return sum;
}

fn water_wind(wa: vec4<f32>, weather: f32) -> vec2<f32> {
    let angle = wa.y + sin(wa.x * 0.037) * 0.35 + weather * 0.42;
    return vec2<f32>(cos(angle), sin(angle));
}

fn water_depth_scale(depth: f32, shore: f32) -> f32 {
    return mix(0.55, 1.0, clamp(depth / 4.0, 0.0, 1.0)) * mix(1.0, 0.62, clamp(shore, 0.0, 1.0));
}

fn water_wave_surface(p: vec2<f32>, depth_scale: f32, wa: vec4<f32>, wb: vec4<f32>, weather: f32) -> vec4<f32> {
    let wind = water_wind(wa, weather);
    let t = wa.x;
    let intensity = max(wa.z, 0.0) * clamp(depth_scale, 0.0, 1.0);
    let layers = clamp(i32(wb.x), 4, 8);
    let warp = vec2<f32>(
        water_fbm(p * 0.035 + wind * t * 0.02, 2),
        water_fbm(p * 0.035 + vec2<f32>(11.3, 5.7) - wind * t * 0.017, 2),
    ) - vec2<f32>(0.5);
    let q = p + warp * 14.0;
    var wavelengths = array<f32, 8>(31.0, 19.0, 11.5, 7.1, 4.3, 2.6, 1.55, 0.95);
    var amps = array<f32, 8>(0.24, 0.17, 0.12, 0.085, 0.06, 0.042, 0.028, 0.018);
    var height = 0.0;
    var dx = 0.0;
    var dz = 0.0;
    var crest = 0.0;
    for (var i = 0; i < 8; i = i + 1) {
        if (i >= layers) {
            break;
        }
        let fi = f32(i);
        let rot = fi * 2.399 + 0.6 + sin(t * (0.13 + fi * 0.011) + fi * 1.7) * 0.35;
        let dir = normalize(vec2<f32>(wind.x * cos(rot) - wind.y * sin(rot), wind.x * sin(rot) + wind.y * cos(rot)));
        let wavelength = wavelengths[i];
        let k = 6.2831853 / wavelength;
        let speed = sqrt(9.81 / k) * 0.72;
        let phase = k * dot(dir, q) - speed * t + fi * 1.37;
        let amp = intensity * amps[i];
        let s = sin(phase);
        let c = cos(phase);
        height = height + amp * s;
        dx = dx + amp * k * dir.x * c;
        dz = dz + amp * k * dir.y * c;
        crest = crest + amp * max(s, 0.0) * (0.35 + fi * 0.04);
    }
    return vec4<f32>(height, dx, dz, crest);
}

fn water_rain_slope(p: vec2<f32>, t: f32) -> vec2<f32> {
    let scaled = p * 1.15;
    let cell = floor(scaled);
    let f = fract(scaled) - vec2<f32>(0.5);
    let h = water_hash(cell);
    let h2 = water_hash(cell + vec2<f32>(17.0, 31.0));
    let cyc = fract(t * (0.9 + h * 0.55) + h2);
    let center = (vec2<f32>(h, h2) - vec2<f32>(0.5)) * 0.42;
    let d = f - center;
    let r = length(d);
    let radius = cyc * 0.52;
    let ring = exp(-abs(r - radius) * 24.0) * (1.0 - cyc) * sin((r - radius) * 34.0);
    return normalize(d + vec2<f32>(0.0001, 0.0)) * ring * 0.55;
}

fn water_micro_slope(world: vec2<f32>, wa: vec4<f32>, wb: vec4<f32>, weather: f32) -> vec2<f32> {
    let t = wa.x;
    let detail = wb.y;
    let wind = water_wind(wa, weather);
    let g1 = water_fbm_grad(world * 0.42 + wind * t * 0.55, 3);
    let g2 = water_fbm_grad(world * 1.15 - vec2<f32>(wind.y, -wind.x) * t * 0.38 + vec2<f32>(4.7, 8.1), 2);
    var slope = (g1 * 0.85 + g2 * 0.55) * detail;
    if (weather > 0.5) {
        slope = slope + water_rain_slope(world, t) * 0.8;
    }
    return slope * 0.95;
}

fn water_displace(world: vec3<f32>, attrs: vec4<f32>, wa: vec4<f32>, wb: vec4<f32>, weather: f32) -> vec3<f32> {
    if (attrs.z < 0.5) {
        return world;
    }
    let scale = water_depth_scale(attrs.x, attrs.y);
    let w = water_wave_surface(world.xz, scale, wa, wb, weather);
    return vec3<f32>(world.x - w.y * 0.28, world.y + w.x * 0.7, world.z - w.z * 0.28);
}

fn water_normal(world: vec2<f32>, geom: vec3<f32>, attrs: vec4<f32>, wa: vec4<f32>, wb: vec4<f32>, weather: f32) -> vec3<f32> {
    if (attrs.z < 0.5) {
        return normalize(geom);
    }
    let scale = water_depth_scale(attrs.x, attrs.y);
    let w = water_wave_surface(world, scale, wa, wb, weather);
    let micro = water_micro_slope(world, wa, wb, weather);
    let slope_x = w.y + micro.x * 0.55;
    let slope_z = w.z + micro.y * 0.55;
    return normalize(vec3<f32>(-slope_x * 1.35, 1.0, -slope_z * 1.35));
}

fn water_fresnel(ndv: f32, f0: f32) -> f32 {
    let x = clamp(1.0 - ndv, 0.0, 1.0);
    let x2 = x * x;
    return f0 + (1.0 - f0) * x2 * x2 * x;
}

fn water_sky(ray: vec3<f32>, top: vec3<f32>, bottom: vec3<f32>, sun_dir: vec3<f32>, sun_strength: f32, moon_dir: vec3<f32>, night: f32) -> vec3<f32> {
    let n = normalize(ray);
    let y = clamp(n.y, 0.0, 1.0);
    let horizon = mix(bottom, top, pow(y, 0.55));
    let sun_dot = max(dot(n, normalize(sun_dir)), 0.0);
    let sun_disc = smoothstep(0.9992, 0.9998, sun_dot) * 7.0 * sun_strength;
    let sun_halo = pow(sun_dot, 48.0) * 0.35 * sun_strength;
    let moon_dot = max(dot(n, normalize(moon_dir)), 0.0);
    let moon_disc = smoothstep(0.9994, 0.9999, moon_dot) * 2.4 * night;
    let moon_halo = pow(moon_dot, 90.0) * 0.22 * night;
    return horizon + vec3<f32>(1.0, 0.88, 0.7) * (sun_disc + sun_halo) + vec3<f32>(0.82, 0.9, 1.0) * (moon_disc + moon_halo);
}

fn water_absorb(distance: f32, tint: vec3<f32>) -> vec3<f32> {
    let d = max(distance, 0.0);
    let c = clamp(tint, vec3<f32>(0.0), vec3<f32>(1.0));
    let ext = (vec3<f32>(1.0) - c) * 0.85 + vec3<f32>(0.07, 0.05, 0.04);
    return exp(-d * ext);
}

fn water_scatter(tint: vec3<f32>, fog: vec3<f32>) -> vec3<f32> {
    let c = clamp(tint, vec3<f32>(0.0), vec3<f32>(1.0));
    let f = clamp(fog, vec3<f32>(0.0), vec3<f32>(1.0));
    return (c * 0.82 + f * 0.32) * 0.95 + vec3<f32>(0.012, 0.022, 0.026);
}

fn water_glint(n: vec3<f32>, view: vec3<f32>, light_dir: vec3<f32>, roughness: f32, strength: f32) -> f32 {
    let l = normalize(light_dir);
    let h = normalize(l - view);
    let ndh = max(dot(n, h), 0.0);
    let a = max(roughness * roughness, 0.0009);
    let a2 = a * a;
    let denom = ndh * ndh * (a2 - 1.0) + 1.0;
    let ggx = a2 / max(3.14159265 * denom * denom, 0.0001);
    let ndv = max(dot(n, -view), 0.0);
    return ggx * water_fresnel(ndv, 0.02) * strength * 0.32;
}

fn water_foam(world: vec2<f32>, depth: f32, shore: f32, crest: f32, intensity: f32, t: f32, weather: f32) -> f32 {
    let drift = vec2<f32>(t * 0.35, -t * 0.24);
    let n1 = water_fbm((world + drift) * 0.85, 3);
    let n2 = water_fbm((world - drift * 0.7) * 2.9 + vec2<f32>(9.0, 4.0), 2);
    let lapping = 0.5 + 0.5 * sin(t * 1.15 + world.x * 0.35 + world.y * 0.28 + n1 * 6.0);
    let band = 0.95 + 0.38 * lapping + weather * 0.14;
    let edge = 1.0 - smoothstep(0.02, band, max(depth, 0.0));
    let shore_band = edge * clamp(shore, 0.0, 1.0);
    let foam_noise = smoothstep(0.36, 0.68, n1 * 0.64 + n2 * 0.36 + lapping * 0.14);
    let shore_foam = shore_band * (0.42 + 0.58 * foam_noise);
    let crest_foam = smoothstep(0.11, 0.3, crest) * smoothstep(0.42, 0.7, n1 * 0.58 + n2 * 0.42);
    let rain_foam = select(0.0, smoothstep(0.6, 0.85, n2) * 0.22, weather > 0.5);
    return clamp((shore_foam * 0.95 + crest_foam * 0.65 + rain_foam) * intensity, 0.0, 1.0);
}

fn water_caustic(p: vec2<f32>, t: f32, strength: f32) -> f32 {
    let a = water_fbm(p * 0.55 + vec2<f32>(t * 0.13, -t * 0.09), 3);
    let b = water_fbm(p * 0.9 - vec2<f32>(t * 0.07, t * 0.11) + vec2<f32>(5.0, 2.0), 2);
    return pow(clamp(1.0 - abs(a + b - 1.0) * 2.4, 0.0, 1.0), 3.0) * strength;
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_order_work_and_keep_jar_base() {
        let params: Vec<WaterParams> = WaterQuality::ALL.iter().map(|q| q.params()).collect();
        for pair in params.windows(2) {
            assert!(pair[0].reflection_steps < pair[1].reflection_steps);
            assert!(pair[0].wave_layers <= pair[1].wave_layers);
            assert!(pair[0].wave_intensity <= pair[1].wave_intensity);
            assert!(pair[0].surface_detail <= pair[1].surface_detail);
            assert!(pair[0].distance <= pair[1].distance);
            assert!(pair[0].roughness >= pair[1].roughness);
        }
        assert_eq!(
            WaterQuality::from_label("CINEMATIC"),
            Some(WaterQuality::Cinematic)
        );
        assert!(WaterQuality::from_label("custom").is_none());
    }

    #[test]
    fn vectors_sanitise_and_freeze_with_animation_off() {
        let wild = WaterParams {
            reflection_steps: 500.0,
            reflection_rays: 0.0,
            refraction_taps: 9.0,
            wave_layers: 99.0,
            wave_intensity: 9.0,
            surface_detail: -3.0,
            foam: 4.0,
            subsurface: 3.0,
            distance: 5.0,
            roughness: 0.0,
            ..WaterParams::default()
        }
        .sanitized();
        assert_eq!(wild.reflection_steps, 96.0);
        assert_eq!(wild.reflection_rays, 1.0);
        assert_eq!(wild.refraction_taps, 4.0);
        assert_eq!(wild.wave_layers, 8.0);
        assert_eq!(wild.surface_detail, 0.0);
        assert_eq!(wild.roughness, 0.02);
        let (a, b, c) = wild.vectors(12.0, false, true);
        assert_eq!(a[0], 0.0);
        assert_eq!(b[0], 8.0);
        assert_eq!(c[1], 96.0);
        let (live, _, _) = wild.vectors(12.0, true, false);
        assert!(live[0] == 12.0);
        assert_eq!(AUTO_WARMUP_FRAMES, 180);
    }

    #[test]
    fn shared_core_drives_raster_and_ray() {
        for needle in [
            "fn water_normal",
            "fn water_fresnel",
            "fn water_absorb",
            "fn water_foam",
            "fn water_sky",
            "fn water_wave_surface",
            "fn water_micro_slope",
            "fn water_rain_slope",
            "fn water_glint",
            "fn water_caustic",
            "fn water_scatter",
        ] {
            assert!(WATER_COMMON.contains(needle));
        }
    }

    #[test]
    fn auto_preset_steps_at_budget() {
        assert_eq!(
            auto_preset_for_p95(22.0, WaterQuality::Ultra),
            WaterQuality::High
        );
        assert_eq!(
            auto_preset_for_p95(22.0, WaterQuality::Low),
            WaterQuality::Low
        );
        assert_eq!(
            auto_preset_for_p95(9.0, WaterQuality::High),
            WaterQuality::Ultra
        );
        assert_eq!(
            auto_preset_for_p95(14.0, WaterQuality::High),
            WaterQuality::High
        );
    }
}
