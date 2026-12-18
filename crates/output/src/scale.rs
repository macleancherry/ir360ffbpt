/// The output-side processing (FR4): gain, max torque scaling, optional
/// invert, a hard clamp to ±1.0 and the `max_output` ceiling. The app may
/// also apply iRacing's parked reduction before torque reaches the stream.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scaling {
    /// Strength multiplier; higher is stronger.
    pub gain: f32,
    /// Torque that maps to 100% (the base's peak torque).
    pub max_torque_nm: f32,
    pub invert: bool,
    /// Hard ceiling, 0.0 to 1.0.
    pub max_output: f32,
}

impl Default for Scaling {
    fn default() -> Self {
        Scaling {
            gain: 1.0,
            max_torque_nm: 12.0,
            invert: false,
            max_output: 1.0,
        }
    }
}

impl Scaling {
    /// `clamp(torque_nm / max_torque_nm * gain, -1, 1)`, inverted if set,
    /// capped at ±max_output. Anything non-finite gives zero.
    pub fn apply(&self, torque_nm: f32) -> f32 {
        let valid = torque_nm.is_finite()
            && self.gain.is_finite()
            && self.max_torque_nm.is_finite()
            && self.max_torque_nm > 0.0;
        if !valid {
            return 0.0;
        }
        let cap = if self.max_output.is_finite() {
            self.max_output.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let f = torque_nm / self.max_torque_nm * self.gain.max(0.0);
        let f = if self.invert { -f } else { f };
        f.clamp(-1.0, 1.0).clamp(-cap, cap)
    }

    /// The sample is held at the output's ceiling (100%, or the safety
    /// limit if lower): what iRacing shows as a red force bar. Reporting
    /// only; it does not change the output.
    pub fn clips(&self, torque_nm: f32) -> bool {
        let out = self.apply(torque_nm).abs();
        let cap = self.max_output.clamp(0.0, 1.0).min(1.0);
        out > 0.0 && out >= cap
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(gain: f32, max_torque_nm: f32, invert: bool, max_output: f32) -> Scaling {
        Scaling {
            gain,
            max_torque_nm,
            invert,
            max_output,
        }
    }

    #[test]
    fn scales_by_max_torque_and_gain() {
        assert_eq!(s(1.0, 12.0, false, 1.0).apply(6.0), 0.5);
        assert_eq!(s(1.0, 12.0, false, 1.0).apply(-3.0), -0.25);
        assert_eq!(s(2.0, 12.0, false, 1.0).apply(3.0), 0.5);
        assert_eq!(s(0.5, 10.0, false, 1.0).apply(4.0), 0.2);
    }

    #[test]
    fn invert_flips_sign() {
        assert_eq!(s(1.0, 12.0, true, 1.0).apply(6.0), -0.5);
        assert_eq!(s(1.0, 12.0, true, 1.0).apply(-6.0), 0.5);
    }

    #[test]
    fn clamps_to_one() {
        assert_eq!(s(1.0, 12.0, false, 1.0).apply(30.0), 1.0);
        assert_eq!(s(3.0, 12.0, false, 1.0).apply(-12.0), -1.0);
        assert_eq!(s(1.0, 12.0, true, 1.0).apply(-30.0), 1.0);
    }

    #[test]
    fn max_output_is_a_ceiling() {
        assert_eq!(s(1.0, 12.0, false, 0.25).apply(12.0), 0.25);
        assert_eq!(s(1.0, 12.0, false, 0.25).apply(-12.0), -0.25);
        assert_eq!(s(1.0, 12.0, false, 0.25).apply(1.2), 0.1);
        assert_eq!(s(1.0, 12.0, false, 5.0).apply(30.0), 1.0);
        assert_eq!(s(1.0, 12.0, false, -1.0).apply(6.0), 0.0);
    }

    #[test]
    fn clipping_is_reported_at_the_ceiling() {
        let full = s(1.0, 40.0, false, 1.0);
        assert!(!full.clips(39.0));
        assert!(full.clips(40.0));
        assert!(full.clips(-80.0));
        assert!(!full.clips(0.0));
        let capped = s(1.0, 40.0, true, 0.5);
        assert!(!capped.clips(10.0));
        assert!(capped.clips(-20.0));
        assert!(!full.clips(f32::NAN));
    }

    #[test]
    fn non_finite_in_zero_out() {
        let ok = Scaling::default();
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(ok.apply(bad), 0.0);
            assert_eq!(s(bad, 12.0, false, 1.0).apply(6.0), 0.0);
            assert_eq!(s(1.0, bad, false, 1.0).apply(6.0), 0.0);
            assert_eq!(s(1.0, 12.0, false, bad).apply(6.0), 0.0);
        }
        assert_eq!(s(1.0, 0.0, false, 1.0).apply(6.0), 0.0);
        assert_eq!(s(1.0, -12.0, false, 1.0).apply(6.0), 0.0);
        assert_eq!(s(-1.0, 12.0, false, 1.0).apply(6.0), 0.0);
    }
}
