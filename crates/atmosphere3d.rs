//! One lighting and fog preset for both the Studio viewport and standalone Player.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Atmosphere3dPreset {
    Day,
    #[default]
    Dusk,
    Night,
}

impl Atmosphere3dPreset {
    /// `(hemi_sky, hemi_ground, hemi_energy, sun_dir, sun_color, sun_energy, turbidity, rayleigh, sky_exposure, fog_color, fog_density)`
    #[allow(clippy::type_complexity)]
    pub fn atmosphere_params(
        self,
    ) -> (
        [f32; 3],
        [f32; 3],
        f32,
        [f32; 3],
        [f32; 3],
        f32,
        f32,
        f32,
        f32,
        [f32; 3],
        f32,
    ) {
        match self {
            Self::Day => (
                [0.62, 0.80, 1.0],
                [0.24, 0.22, 0.18],
                0.95,
                [0.45, 0.82, 0.35],
                [1.0, 0.96, 0.88],
                2.1,
                3.2,
                1.4,
                0.85,
                [0.65, 0.78, 0.94],
                0.008,
            ),
            Self::Dusk => (
                [0.48, 0.42, 0.72],
                [0.22, 0.14, 0.12],
                0.85,
                [0.72, 0.19, -0.68],
                [1.0, 0.62, 0.32],
                1.95,
                7.5,
                4.3,
                0.58,
                [0.39, 0.22, 0.63],
                0.012,
            ),
            Self::Night => (
                [0.14, 0.20, 0.42],
                [0.06, 0.08, 0.14],
                0.55,
                [-0.35, 0.48, -0.72],
                [0.52, 0.68, 1.0],
                0.85,
                2.0,
                0.6,
                0.35,
                [0.07, 0.10, 0.20],
                0.016,
            ),
        }
    }
}
