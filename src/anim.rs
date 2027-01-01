/// Lightweight, Apple iOS-inspired damped spring & ease animator.
/// Once a spring converges within epsilon, it snaps cleanly to its target
/// so idle frames consume zero CPU/GPU wakeups.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub epsilon: f32,
    pub settled: bool,
}

#[allow(dead_code)]
impl Spring {
    pub fn new(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            stiffness,
            damping,
            epsilon: 0.08,
            settled: true,
        }
    }

    /// Snappy iOS spring tuned for smooth caret & interactive controls.
    pub fn snappy(initial: f32) -> Self {
        Self::new(initial, 420.0, 38.0)
    }

    /// Silky scroll / sheet spring tuned for panel & palette slides.
    pub fn ios_sheet(initial: f32) -> Self {
        Self::new(initial, 320.0, 34.0)
    }

    /// Ultra-smooth scroll interpolation spring.
    pub fn scroll(initial: f32) -> Self {
        Self::new(initial, 360.0, 36.0)
    }

    pub fn snap_to(&mut self, val: f32) {
        self.value = val;
        self.target = val;
        self.velocity = 0.0;
        self.settled = true;
    }

    pub fn set_target(&mut self, target: f32) {
        if (self.target - target).abs() > 1e-4 {
            self.target = target;
            self.settled = false;
        }
    }

    /// Advance the spring by `dt` seconds. Returns `true` if still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.settled {
            return false;
        }
        let dt = dt.clamp(0.0005, 0.033);
        // Split into 2 semi-implicit Euler substeps for unconditional stability
        let sub_dt = dt * 0.5;
        for _ in 0..2 {
            let disp = self.value - self.target;
            let accel = -self.stiffness * disp - self.damping * self.velocity;
            self.velocity += accel * sub_dt;
            self.value += self.velocity * sub_dt;
        }

        if (self.target - self.value).abs() < self.epsilon && self.velocity.abs() < 0.8 {
            self.value = self.target;
            self.velocity = 0.0;
            self.settled = true;
            return false;
        }
        true
    }
}

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    1.0 - inv * inv * inv
}

#[inline]
#[allow(dead_code)]
pub fn ease_out_back_subtle(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 0.85;
    let c3 = c1 + 1.0;
    let tm1 = t - 1.0;
    1.0 + c3 * tm1 * tm1 * tm1 + c1 * tm1 * tm1
}
