//! Desktop-layer rotating Yuki Nagato (`yuki_nagato_gekitou_wii`) sprite state, slow
//! fade-out/fade-in transitions, natural eye blinking, notification mouth cadence,
//! and per-variant RGBA8 pixel eviction.

use std::time::{Duration, Instant};

use sina_core::widget::RuntimeBridge;
use waywi::prelude::*;

/// Smooth fade-out and fade-in duration per half-transition (640 ms).
const FADE_DURATION: Duration = Duration::from_millis(640);

// --- Embedded 2x seamlessly upscaled (`waifu2x-ncnn-vulkan` cunet n=1 TTA) lossless WebP slices ---
// Total embedded size: ~318 KB (40 slices including speaking M1/M2 mouths for notification reaction).
// Zero `CW03` compact duplicates, zero CSV/JSON parsing at runtime.

const SP00_A: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/CHARA_03_SP00_A.webp");
const SP00_D: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/CHARA_03_SP00_D.webp");
const SP01_A: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/CHARA_03_SP01_A.webp");
const SP01_D: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/CHARA_03_SP01_D.webp");
const SP02_A: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/CHARA_03_SP02_A.webp");
const SP02_D: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/CHARA_03_SP02_D.webp");

const SP00_NORM_E1: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP00_00_Normal01.webp");
const SP00_NORM_E2: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP00_00_Normal02.webp");
const SP00_NORM_E3: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP00_00_Normal03.webp");
const SP00_NORM_M1: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP00_00_Normal01.webp"
);
const SP00_NORM_M2: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP00_00_Normal02.webp"
);
const SP00_NORM_M3: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP00_00_Normal03.webp"
);

const SP00_GLASS_E1: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP00_01_glass01.webp");
const SP00_GLASS_E2: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP00_01_glass02.webp");
const SP00_GLASS_E3: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP00_01_glass03.webp");
const SP00_GLASS_M1: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP00_01_glass01.webp");
const SP00_GLASS_M2: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP00_01_glass02.webp");
const SP00_GLASS_M3: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP00_01_glass03.webp");

const SP00_GLOOM_E1: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP00_02_gloom01.webp");
const SP00_GLOOM_E2: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP00_02_gloom02.webp");
const SP00_GLOOM_E3: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP00_02_gloom03.webp");
const SP00_GLOOM_M1: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP00_02_gloom01.webp");
const SP00_GLOOM_M2: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP00_02_gloom02.webp");
const SP00_GLOOM_M3: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP00_02_gloom03.webp");

const SP00_GGLASS_E1: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP00_03_gloomglass01.webp"
);
const SP00_GGLASS_E2: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP00_03_gloomglass02.webp"
);
const SP00_GGLASS_E3: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP00_03_gloomglass03.webp"
);
const SP00_GGLASS_M1: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP00_03_gloomglass01.webp"
);
const SP00_GGLASS_M2: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP00_03_gloomglass02.webp"
);
const SP00_GGLASS_M3: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP00_03_gloomglass03.webp"
);

const SP01_NORM_E1: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP01_00_Normal01.webp");
const SP01_NORM_E2: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP01_00_Normal02.webp");
const SP01_NORM_E3: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP01_00_Normal03.webp");
const SP01_NORM_M1: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP01_00_Normal01.webp"
);
const SP01_NORM_M2: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP01_00_Normal02.webp"
);
const SP01_NORM_M3: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP01_00_Normal03.webp"
);

const SP02_NORM_E1: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP02_00_Normal01.webp");
const SP02_NORM_E2: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP02_00_Normal02.webp");
const SP02_NORM_E3: &[u8] =
    include_bytes!("../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceEyeSP02_00_Normal03.webp");
const SP02_NORM_M1: &[u8] = include_bytes!(
    "../assets/sprites/yuki_nagato_gekitou_wii/2x/C03FaceMouthSP02_00_Normal01.webp"
);

#[derive(Debug, Clone, Copy)]
pub struct SliceRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct PoseGeometry {
    pub canvas_w: f32,
    pub canvas_h: f32,
    /// Target fraction of `screen_height` for clean proportions.
    pub target_height_ratio: f32,
    pub top_hair: SliceRect,
    pub eyes: SliceRect,
    pub mouth: SliceRect,
    pub body: SliceRect,
}

#[derive(Debug, Clone, Copy)]
pub struct VariantSpec {
    pub geometry: PoseGeometry,
    pub top_hair_bytes: &'static [u8],
    pub body_bytes: &'static [u8],
    pub eye_open_bytes: &'static [u8],
    pub eye_half_bytes: &'static [u8],
    pub eye_closed_bytes: &'static [u8],
    pub mouth_closed_bytes: &'static [u8],
    pub mouth_half_bytes: Option<&'static [u8]>,
    pub mouth_open_bytes: Option<&'static [u8]>,
}

const GEOM_SP00: PoseGeometry = PoseGeometry {
    canvas_w: 236.0,
    canvas_h: 584.0,
    target_height_ratio: 0.86,
    top_hair: SliceRect {
        x: 17.0,
        y: 0.0,
        w: 202.0,
        h: 80.0,
    },
    eyes: SliceRect {
        x: 25.0,
        y: 80.0,
        w: 206.0,
        h: 58.0,
    },
    mouth: SliceRect {
        x: 57.0,
        y: 138.0,
        w: 128.0,
        h: 24.0,
    },
    body: SliceRect {
        x: 0.0,
        y: 162.0,
        w: 236.0,
        h: 422.0,
    },
};

const GEOM_SP01: PoseGeometry = PoseGeometry {
    canvas_w: 234.0,
    canvas_h: 574.0,
    target_height_ratio: 0.86,
    top_hair: SliceRect {
        x: 26.0,
        y: 0.0,
        w: 178.0,
        h: 84.0,
    },
    eyes: SliceRect {
        x: 26.0,
        y: 84.0,
        w: 188.0,
        h: 58.0,
    },
    mouth: SliceRect {
        x: 59.0,
        y: 142.0,
        w: 124.0,
        h: 16.0,
    },
    body: SliceRect {
        x: 0.0,
        y: 158.0,
        w: 234.0,
        h: 416.0,
    },
};

const GEOM_SP02: PoseGeometry = PoseGeometry {
    canvas_w: 360.0,
    canvas_h: 474.0,
    target_height_ratio: 0.76,
    top_hair: SliceRect {
        x: 97.0,
        y: 0.0,
        w: 188.0,
        h: 84.0,
    },
    eyes: SliceRect {
        x: 111.0,
        y: 84.0,
        w: 184.0,
        h: 54.0,
    },
    mouth: SliceRect {
        x: 161.0,
        y: 138.0,
        w: 126.0,
        h: 60.0,
    },
    body: SliceRect {
        x: 0.0,
        y: 198.0,
        w: 360.0,
        h: 276.0,
    },
};

/// All 6 full-resolution Yuki Nagato Wii poses & expressions in rotation order.
pub const DESKTOP_VARIANTS: [VariantSpec; 6] = [
    VariantSpec {
        geometry: GEOM_SP00,
        top_hair_bytes: SP00_A,
        body_bytes: SP00_D,
        eye_open_bytes: SP00_NORM_E1,
        eye_half_bytes: SP00_NORM_E2,
        eye_closed_bytes: SP00_NORM_E3,
        mouth_closed_bytes: SP00_NORM_M3,
        mouth_half_bytes: Some(SP00_NORM_M2),
        mouth_open_bytes: Some(SP00_NORM_M1),
    },
    VariantSpec {
        geometry: GEOM_SP00,
        top_hair_bytes: SP00_A,
        body_bytes: SP00_D,
        eye_open_bytes: SP00_GLASS_E1,
        eye_half_bytes: SP00_GLASS_E2,
        eye_closed_bytes: SP00_GLASS_E3,
        mouth_closed_bytes: SP00_GLASS_M3,
        mouth_half_bytes: Some(SP00_GLASS_M2),
        mouth_open_bytes: Some(SP00_GLASS_M1),
    },
    VariantSpec {
        geometry: GEOM_SP01,
        top_hair_bytes: SP01_A,
        body_bytes: SP01_D,
        eye_open_bytes: SP01_NORM_E1,
        eye_half_bytes: SP01_NORM_E2,
        eye_closed_bytes: SP01_NORM_E3,
        mouth_closed_bytes: SP01_NORM_M3,
        mouth_half_bytes: Some(SP01_NORM_M2),
        mouth_open_bytes: Some(SP01_NORM_M1),
    },
    VariantSpec {
        geometry: GEOM_SP02,
        top_hair_bytes: SP02_A,
        body_bytes: SP02_D,
        eye_open_bytes: SP02_NORM_E1,
        eye_half_bytes: SP02_NORM_E2,
        eye_closed_bytes: SP02_NORM_E3,
        mouth_closed_bytes: SP02_NORM_M1,
        mouth_half_bytes: None,
        mouth_open_bytes: None,
    },
    VariantSpec {
        geometry: GEOM_SP00,
        top_hair_bytes: SP00_A,
        body_bytes: SP00_D,
        eye_open_bytes: SP00_GLOOM_E1,
        eye_half_bytes: SP00_GLOOM_E2,
        eye_closed_bytes: SP00_GLOOM_E3,
        mouth_closed_bytes: SP00_GLOOM_M3,
        mouth_half_bytes: Some(SP00_GLOOM_M2),
        mouth_open_bytes: Some(SP00_GLOOM_M1),
    },
    VariantSpec {
        geometry: GEOM_SP00,
        top_hair_bytes: SP00_A,
        body_bytes: SP00_D,
        eye_open_bytes: SP00_GGLASS_E1,
        eye_half_bytes: SP00_GGLASS_E2,
        eye_closed_bytes: SP00_GGLASS_E3,
        mouth_closed_bytes: SP00_GGLASS_M3,
        mouth_half_bytes: Some(SP00_GGLASS_M2),
        mouth_open_bytes: Some(SP00_GGLASS_M1),
    },
];

#[derive(Debug, Clone, Copy)]
pub struct LoadedVariantAssets {
    pub top_hair: ImageAsset,
    pub body: ImageAsset,
    pub eye_open: ImageAsset,
    pub eye_half: ImageAsset,
    pub eye_closed: ImageAsset,
    pub mouth_closed: ImageAsset,
    pub mouth_half: Option<ImageAsset>,
    pub mouth_open: Option<ImageAsset>,
}

impl LoadedVariantAssets {
    fn load(spec: &VariantSpec, bridge: &mut dyn RuntimeBridge) -> Option<Self> {
        let mouth_half = match spec.mouth_half_bytes {
            Some(bytes) => Some(bridge.load_image_static(bytes).ok()?),
            None => None,
        };
        let mouth_open = match spec.mouth_open_bytes {
            Some(bytes) => Some(bridge.load_image_static(bytes).ok()?),
            None => None,
        };
        Some(Self {
            top_hair: bridge.load_image_static(spec.top_hair_bytes).ok()?,
            body: bridge.load_image_static(spec.body_bytes).ok()?,
            eye_open: bridge.load_image_static(spec.eye_open_bytes).ok()?,
            eye_half: bridge.load_image_static(spec.eye_half_bytes).ok()?,
            eye_closed: bridge.load_image_static(spec.eye_closed_bytes).ok()?,
            mouth_closed: bridge.load_image_static(spec.mouth_closed_bytes).ok()?,
            mouth_half,
            mouth_open,
        })
    }

    fn evict_unique_pixels(&self, next: Option<&Self>, bridge: &mut dyn RuntimeBridge) {
        let keep = |id: ImageAsset| {
            next.is_some_and(|n| {
                n.top_hair.id == id.id
                    || n.body.id == id.id
                    || n.eye_open.id == id.id
                    || n.eye_half.id == id.id
                    || n.eye_closed.id == id.id
                    || n.mouth_closed.id == id.id
                    || n.mouth_half.is_some_and(|m| m.id == id.id)
                    || n.mouth_open.is_some_and(|m| m.id == id.id)
            })
        };
        for asset in [
            Some(self.top_hair),
            Some(self.body),
            Some(self.eye_open),
            Some(self.eye_half),
            Some(self.eye_closed),
            Some(self.mouth_closed),
            self.mouth_half,
            self.mouth_open,
        ]
        .into_iter()
        .flatten()
        {
            if !keep(asset) {
                // Best-effort pixel eviction for outgoing sprite slices.
                let _ = bridge.evict_image_pixels(asset);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouthFrame {
    Closed,
    HalfOpen,
    Open,
}

/// Calm two-syllable speech cadence played when an incoming notification arrives.
const MOUTH_REACT_STEPS: [(MouthFrame, Duration); 7] = [
    (MouthFrame::HalfOpen, Duration::from_millis(85)),
    (MouthFrame::Open, Duration::from_millis(150)),
    (MouthFrame::HalfOpen, Duration::from_millis(85)),
    (MouthFrame::Closed, Duration::from_millis(120)),
    (MouthFrame::HalfOpen, Duration::from_millis(85)),
    (MouthFrame::Open, Duration::from_millis(170)),
    (MouthFrame::HalfOpen, Duration::from_millis(90)),
];

const FADE_SPEC: TransitionSpec = TransitionSpec::tween(FADE_DURATION, Easing::CubicOut);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpriteFadePhase {
    Hold {
        elapsed_secs: u16,
    },
    FadingOut {
        motion: Motion<f32>,
        next_idx: usize,
    },
    FadingIn {
        motion: Motion<f32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlinkPhase {
    #[default]
    Open,
    HalfClosing,
    Closed,
    HalfOpening,
}

impl BlinkPhase {
    #[must_use]
    pub const fn duration(self) -> Duration {
        match self {
            Self::Open => Duration::from_millis(4200),
            Self::HalfClosing | Self::HalfOpening => Duration::from_millis(75),
            Self::Closed => Duration::from_millis(110),
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Open => Self::HalfClosing,
            Self::HalfClosing => Self::Closed,
            Self::Closed => Self::HalfOpening,
            Self::HalfOpening => Self::Open,
        }
    }
}

#[derive(Debug)]
pub struct DesktopSpriteState {
    pub active_idx: usize,
    pub phase: SpriteFadePhase,
    pub blink: BlinkPhase,
    pub mouth_step: Option<usize>,
    pub mouth_nonce: u32,
    pub active_assets: Option<LoadedVariantAssets>,
    cached_handles: [Option<LoadedVariantAssets>; 6],
}

impl Default for DesktopSpriteState {
    fn default() -> Self {
        Self {
            active_idx: 0,
            phase: SpriteFadePhase::Hold { elapsed_secs: 0 },
            blink: BlinkPhase::Open,
            mouth_step: None,
            mouth_nonce: 0,
            active_assets: None,
            cached_handles: [None; 6],
        }
    }
}

impl DesktopSpriteState {
    /// Initializes the first desktop sprite variant and starts a gentle initial fade-in.
    pub fn ensure_loaded(&mut self, bridge: &mut dyn RuntimeBridge) {
        if self.active_assets.is_some() {
            return;
        }
        let idx = self.active_idx % DESKTOP_VARIANTS.len();
        if let Some(loaded) = self.load_or_cached(idx, bridge) {
            self.active_assets = Some(loaded);
            let mut motion = Motion::new(0.0);
            motion.retarget(1.0, FADE_SPEC, Instant::now());
            self.phase = SpriteFadePhase::FadingIn { motion };
            self.blink = BlinkPhase::Open;
        }
    }

    fn load_or_cached(
        &mut self,
        idx: usize,
        bridge: &mut dyn RuntimeBridge,
    ) -> Option<LoadedVariantAssets> {
        if let Some(cached) = self.cached_handles[idx] {
            return Some(cached);
        }
        let loaded = LoadedVariantAssets::load(&DESKTOP_VARIANTS[idx], bridge)?;
        self.cached_handles[idx] = Some(loaded);
        Some(loaded)
    }

    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.active_assets.is_some()
    }

    #[must_use]
    pub const fn is_fading(&self) -> bool {
        !matches!(self.phase, SpriteFadePhase::Hold { .. })
    }

    /// Computes `(scale, sprite_w, sprite_h, margin_right)` scaled by `scale_mult` (`0.70..=1.15`)
    /// and horizontally centered around `pos_x_ratio` (`0.10..=0.90`).
    #[must_use]
    pub fn layout_metrics_scaled(
        &self,
        bar_width: f32,
        screen_height: f32,
        scale_mult: f32,
        pos_x_ratio: f32,
    ) -> (f32, f32, f32, f32) {
        let geom = self.current_geometry();
        let mult = scale_mult.clamp(0.70, 1.15);
        let scale =
            ((screen_height * geom.target_height_ratio * mult) / geom.canvas_h).clamp(0.45, 2.5);
        let sprite_w = (geom.canvas_w * scale).round().max(1.0);
        let sprite_h = (geom.canvas_h * scale).round().max(1.0);
        let target_center_x = bar_width * pos_x_ratio.clamp(0.10, 0.90);
        let margin_right = (bar_width - (target_center_x + sprite_w * 0.5))
            .clamp(8.0, (bar_width - sprite_w - 8.0).max(8.0))
            .round();
        (scale, sprite_w, sprite_h, margin_right)
    }

    /// Evicts active decoded RGBA8 pixels and clears `active_assets` when disabled.
    pub fn unload_and_evict(&mut self, bridge: &mut dyn RuntimeBridge) {
        if let Some(prev) = self.active_assets.take() {
            prev.evict_unique_pixels(None, bridge);
        }
        self.mouth_step = None;
        self.phase = SpriteFadePhase::Hold { elapsed_secs: 0 };
    }

    /// Immediately switches to an explicit pose index (`0..6`), evicting old variant pixels.
    pub fn set_pose_instant(&mut self, target_idx: usize, bridge: &mut dyn RuntimeBridge) {
        let idx = target_idx % DESKTOP_VARIANTS.len();
        if !self.is_visible() {
            self.active_idx = idx;
            return;
        }
        if self.active_idx == idx {
            self.phase = SpriteFadePhase::Hold { elapsed_secs: 0 };
            return;
        }
        let prev_assets = self.active_assets;
        let next_assets = self.load_or_cached(idx, bridge);
        if let Some(prev) = prev_assets {
            prev.evict_unique_pixels(next_assets.as_ref(), bridge);
        }
        self.active_idx = idx;
        self.active_assets = next_assets;
        self.blink = BlinkPhase::Open;
        self.mouth_step = None;
        self.phase = SpriteFadePhase::Hold { elapsed_secs: 0 };
    }

    #[must_use]
    pub fn opacity(&self) -> f32 {
        match self.phase {
            SpriteFadePhase::Hold { .. } => 1.0,
            SpriteFadePhase::FadingOut { motion, .. } | SpriteFadePhase::FadingIn { motion } => {
                motion.value().clamp(0.0, 1.0)
            }
        }
    }

    #[must_use]
    pub fn current_geometry(&self) -> PoseGeometry {
        DESKTOP_VARIANTS[self.active_idx % DESKTOP_VARIANTS.len()].geometry
    }

    #[must_use]
    pub fn current_eye_asset(&self) -> Option<ImageAsset> {
        let assets = self.active_assets?;
        Some(match self.blink {
            BlinkPhase::Open => assets.eye_open,
            BlinkPhase::HalfClosing | BlinkPhase::HalfOpening => assets.eye_half,
            BlinkPhase::Closed => assets.eye_closed,
        })
    }

    #[must_use]
    pub fn current_mouth_frame(&self) -> MouthFrame {
        self.mouth_step
            .and_then(|idx| MOUTH_REACT_STEPS.get(idx))
            .map_or(MouthFrame::Closed, |(frame, _)| *frame)
    }

    #[must_use]
    pub fn current_mouth_asset(&self) -> Option<ImageAsset> {
        let assets = self.active_assets?;
        Some(match self.current_mouth_frame() {
            MouthFrame::Closed => assets.mouth_closed,
            MouthFrame::HalfOpen => assets.mouth_half.unwrap_or(assets.mouth_closed),
            MouthFrame::Open => assets.mouth_open.unwrap_or(assets.mouth_closed),
        })
    }

    /// Returns `(nonce, step, duration)` when a notification mouth-reaction timer should be active.
    #[must_use]
    pub fn mouth_timer(&self) -> Option<(u32, u8, Duration)> {
        let step = self.mouth_step?;
        let (_, dur) = MOUTH_REACT_STEPS.get(step)?;
        Some((self.mouth_nonce, step as u8, *dur))
    }

    /// Triggers a calm mouth reaction on incoming notification (no-op on `SP02` book pose which
    /// only has a single static closed-mouth frame).
    pub fn trigger_mouth_react(&mut self) {
        let Some(assets) = self.active_assets else {
            return;
        };
        if assets.mouth_open.is_none() && assets.mouth_half.is_none() {
            return;
        }
        self.mouth_nonce = self.mouth_nonce.wrapping_add(1);
        self.mouth_step = Some(0);
    }

    pub fn step_mouth(&mut self) {
        let Some(step) = self.mouth_step else {
            return;
        };
        let next = step + 1;
        if next < MOUTH_REACT_STEPS.len() {
            self.mouth_step = Some(next);
        } else {
            self.mouth_step = None;
        }
    }

    /// Triggers a smooth fade-out -> next variant -> fade-in rotation (used for idle timer).
    pub fn trigger_rotate(&mut self) {
        if !self.is_visible() {
            return;
        }
        let next_idx = (self.active_idx + 1) % DESKTOP_VARIANTS.len();
        let now = Instant::now();
        match self.phase {
            SpriteFadePhase::Hold { .. } => {
                let mut motion = Motion::new(1.0);
                motion.retarget(0.0, FADE_SPEC, now);
                self.phase = SpriteFadePhase::FadingOut { motion, next_idx };
            }
            SpriteFadePhase::FadingIn { mut motion } => {
                motion.retarget(0.0, FADE_SPEC, now);
                self.phase = SpriteFadePhase::FadingOut { motion, next_idx };
            }
            SpriteFadePhase::FadingOut { .. } => {}
        }
    }

    /// Instantly switches to the next sprite variant with zero fade delay (used on workspace switch),
    /// evicting the outgoing variant's unique decoded RGBA8 pixels immediately.
    pub fn rotate_instant(&mut self, bridge: &mut dyn RuntimeBridge) {
        if !self.is_visible() {
            return;
        }
        let next_idx = (self.active_idx + 1) % DESKTOP_VARIANTS.len();
        let prev_assets = self.active_assets;
        let next_assets = self.load_or_cached(next_idx, bridge);
        if let Some(prev) = prev_assets {
            prev.evict_unique_pixels(next_assets.as_ref(), bridge);
        }
        self.active_idx = next_idx;
        self.active_assets = next_assets;
        self.blink = BlinkPhase::Open;
        self.mouth_step = None;
        self.phase = SpriteFadePhase::Hold { elapsed_secs: 0 };
    }

    /// Called once per second from `SystemEvent::TimeTick`; triggers rotation after `hold_secs` if
    /// `auto_rotate` is enabled.
    pub fn tick_second_with(&mut self, hold_secs: u16, auto_rotate: bool) {
        if !self.is_visible() || !auto_rotate {
            return;
        }
        let limit = hold_secs.max(1);
        if let SpriteFadePhase::Hold {
            ref mut elapsed_secs,
        } = self.phase
        {
            *elapsed_secs = elapsed_secs.saturating_add(1);
            if *elapsed_secs >= limit {
                self.trigger_rotate();
            }
        }
    }

    /// Advances the VSync fade animation, swapping and evicting old variant pixels at opacity 0.
    pub fn advance_fade(&mut self, now: Instant, bridge: &mut dyn RuntimeBridge) {
        match self.phase {
            SpriteFadePhase::Hold { .. } => {}
            SpriteFadePhase::FadingOut {
                mut motion,
                next_idx,
            } => {
                let tick = motion.tick(now);
                if !tick.active {
                    let prev_assets = self.active_assets;
                    let next_assets = self.load_or_cached(next_idx, bridge);
                    if let Some(prev) = prev_assets {
                        prev.evict_unique_pixels(next_assets.as_ref(), bridge);
                    }
                    self.active_idx = next_idx;
                    self.active_assets = next_assets;
                    self.blink = BlinkPhase::Open;
                    self.mouth_step = None;
                    let mut fade_in = Motion::new(0.0);
                    fade_in.retarget(1.0, FADE_SPEC, now);
                    self.phase = SpriteFadePhase::FadingIn { motion: fade_in };
                } else {
                    self.phase = SpriteFadePhase::FadingOut { motion, next_idx };
                }
            }
            SpriteFadePhase::FadingIn { mut motion } => {
                let tick = motion.tick(now);
                if !tick.active {
                    self.phase = SpriteFadePhase::Hold { elapsed_secs: 0 };
                } else {
                    self.phase = SpriteFadePhase::FadingIn { motion };
                }
            }
        }
    }

    pub fn step_blink(&mut self) {
        if self.is_visible() {
            self.blink = self.blink.next();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blink_phase_cycles_through_all_four_states() {
        let p = BlinkPhase::Open;
        assert_eq!(p.next(), BlinkPhase::HalfClosing);
        assert_eq!(p.next().next(), BlinkPhase::Closed);
        assert_eq!(p.next().next().next(), BlinkPhase::HalfOpening);
        assert_eq!(p.next().next().next().next(), BlinkPhase::Open);
        assert!(p.duration() > BlinkPhase::Closed.duration());
    }

    #[test]
    fn layout_metrics_respect_horizontal_position_ratio() {
        let state = DesktopSpriteState::default();
        let (_, w_right, _, margin_right_default) =
            state.layout_metrics_scaled(1920.0, 1080.0, 1.0, 0.7358);
        let (_, w_left, _, margin_right_left) =
            state.layout_metrics_scaled(1920.0, 1080.0, 1.0, 0.25);
        assert!((w_right - w_left).abs() < 0.01);
        assert!(margin_right_left > margin_right_default);
    }
}
