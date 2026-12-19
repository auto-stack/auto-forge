//! Shared by the standalone Player and Studio. Keep this module free of engine dependencies.

const TICKS_PER_SECOND: f64 = 60.0;
pub const FIXED_DT: f32 = 1.0 / TICKS_PER_SECOND as f32;

#[derive(Clone, Debug, Default)]
pub(super) struct Play3dClock {
    fraction: f64,
    held_jump: bool,
    pending_jump: bool,
}

impl Play3dClock {
    /// Keep the fractional tick between frames. Limit stalls to six ticks of catch-up.
    pub(super) fn advance(&mut self, dt: f32, jump_pressed: bool) -> u32 {
        if !dt.is_finite() || dt <= 0.0 {
            return 0;
        }
        self.pending_jump |= jump_pressed && !self.held_jump;
        self.held_jump = jump_pressed;
        self.fraction += f64::from(dt).min(0.1) * TICKS_PER_SECOND;
        // Rounded f32 frame durations can fall just short of an integer tick.
        let nearest = self.fraction.round();
        if nearest >= 1.0 && (self.fraction - nearest).abs() < 1e-5 {
            self.fraction = nearest;
        }
        let ticks = self.fraction.floor();
        self.fraction -= ticks;
        ticks as u32
    }

    /// A press and release between ticks must still reach the next physics step.
    pub(super) fn take_jump(&mut self) -> bool {
        std::mem::take(&mut self.pending_jump)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan046_clock_keeps_fraction_and_buffers_one_jump() {
        let mut clock = Play3dClock::default();
        for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(clock.advance(invalid, true), 0);
        }
        assert!(!clock.take_jump());
        assert_eq!(clock.advance(FIXED_DT / 2.0, true), 0);
        assert_eq!(clock.advance(FIXED_DT / 2.0, false), 1);
        assert!(clock.take_jump());
        assert!(!clock.take_jump());
        assert_eq!(clock.advance(10.0, false), 6);
    }
}
