//! Changing the rotation range from the wheel's own buttons, ported from
//! `gui.py` (`on_button_press`, `add_range`).
//!
//! A combination of "toggle" buttons grabs the wheel (games stop seeing
//! it); while grabbed, eight buttons set or nudge the range. Buttons are
//! numbered like `normalize::button_index`; the hat counts as 100 (left),
//! 101 (right), 102 (up) and 103 (down), and only reports presses.

use serde::Serialize;

/// What each step of the setup asks for (index 0 = toggle buttons).
pub const SETUP_STEPS: [&str; 9] = [
    "toggle",
    "range_270",
    "range_360",
    "range_540",
    "range_900",
    "plus_10",
    "minus_10",
    "plus_90",
    "minus_90",
];

/// Button for each action; `None` = not assigned.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ButtonConfig {
    pub toggle: Vec<u16>,
    /// 270°, 360°, 540°, 900°, +10°, −10°, +90°, −90°.
    pub actions: [Option<u16>; 8],
}

impl ButtonConfig {
    /// Reads the Python app's `button_toggle` / `button_config` values
    /// (comma-separated, -1 = unset).
    pub fn from_python(toggle: &str, config: &str) -> Self {
        let nums =
            |s: &str| -> Vec<i32> { s.split(',').filter_map(|v| v.trim().parse().ok()).collect() };
        let mut c = Self {
            toggle: nums(toggle)
                .into_iter()
                .filter(|&v| v >= 0)
                .map(|v| v as u16)
                .collect(),
            ..Default::default()
        };
        for (slot, v) in c.actions.iter_mut().zip(nums(config)) {
            *slot = (v >= 0).then_some(v as u16);
        }
        c
    }

    pub fn to_python(&self) -> (String, String) {
        let toggle = if self.toggle.is_empty() {
            "-1".to_owned()
        } else {
            join(self.toggle.iter().map(|&v| v as i32))
        };
        let config = join(self.actions.iter().map(|a| a.map_or(-1, |v| v as i32)));
        (toggle, config)
    }

    pub fn is_set(&self) -> bool {
        !self.toggle.is_empty()
    }
}

fn join(it: impl Iterator<Item = i32>) -> String {
    it.map(|v| v.to_string()).collect::<Vec<_>>().join(",")
}

/// What a button press asks the app to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    SetRange(u16),
    AddRange(i16),
    /// Grab (true) or release (false) the wheel.
    Grab(bool),
    /// Setup moved to this step (`SETUP_STEPS` index).
    SetupStep(usize),
    /// Setup finished; save `config`.
    SetupDone(ButtonConfig),
}

#[derive(Debug, Default)]
pub struct ButtonHandler {
    pub config: ButtonConfig,
    pub grabbed: bool,
    pressed_toggles: usize,
    setup: Option<(usize, ButtonConfig)>,
}

impl ButtonHandler {
    pub fn new(config: ButtonConfig) -> Self {
        Self {
            config,
            ..Default::default()
        }
    }

    pub fn setup_step(&self) -> Option<usize> {
        self.setup.as_ref().map(|s| s.0)
    }

    pub fn start_setup(&mut self) {
        self.setup = Some((0, ButtonConfig::default()));
        self.pressed_toggles = 0;
    }

    pub fn cancel_setup(&mut self) {
        self.setup = None;
        self.pressed_toggles = 0;
    }

    /// Handles a press (`pressed`) or release. `enabled` is the profile's
    /// "use buttons" setting.
    pub fn handle(&mut self, button: u16, pressed: bool, enabled: bool) -> Vec<Action> {
        if let Some((step, cfg)) = &mut self.setup {
            if *step == 0 {
                // Hold the toggle buttons together; releasing them all ends
                // the step.
                if button < 100 {
                    if pressed {
                        self.pressed_toggles += 1;
                        if !cfg.toggle.contains(&button) {
                            cfg.toggle.push(button);
                        }
                    } else {
                        self.pressed_toggles = self.pressed_toggles.saturating_sub(1);
                        if self.pressed_toggles == 0 && !cfg.toggle.is_empty() {
                            *step = 1;
                            return vec![Action::SetupStep(1)];
                        }
                    }
                }
                return vec![];
            }
            if pressed {
                cfg.actions[*step - 1] = Some(button);
                *step += 1;
                if *step >= SETUP_STEPS.len() {
                    let cfg = cfg.clone();
                    self.setup = None;
                    self.config = cfg.clone();
                    return vec![Action::SetupDone(cfg)];
                }
                return vec![Action::SetupStep(*step)];
            }
            return vec![];
        }

        if !enabled {
            return vec![];
        }
        let mut out = Vec::new();
        if self.grabbed && self.pressed_toggles == 0 && pressed {
            const ACTIONS: [Action; 8] = [
                Action::SetRange(270),
                Action::SetRange(360),
                Action::SetRange(540),
                Action::SetRange(900),
                Action::AddRange(10),
                Action::AddRange(-10),
                Action::AddRange(90),
                Action::AddRange(-90),
            ];
            for (slot, action) in self.config.actions.iter().zip(ACTIONS) {
                if *slot == Some(button) {
                    out.push(action);
                }
            }
        }
        if self.config.toggle.contains(&button) {
            if pressed {
                self.pressed_toggles += 1;
                if self.pressed_toggles == self.config.toggle.len() {
                    self.grabbed = !self.grabbed;
                    out.push(Action::Grab(self.grabbed));
                }
            } else {
                self.pressed_toggles = self.pressed_toggles.saturating_sub(1);
            }
        }
        out
    }
}

/// The new range for `AddRange`, kept within 40..=max like `add_range`.
pub fn add_range(current: u16, delta: i16, max: u16) -> u16 {
    (current as i32 + delta as i32).clamp(40, max as i32) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_format_round_trips() {
        let c = ButtonConfig::from_python("4,5", "0,1,-1,-1,2,3,-1,-1");
        assert_eq!(c.toggle, [4, 5]);
        assert_eq!(c.actions[0], Some(0));
        assert_eq!(c.actions[2], None);
        assert_eq!(c.to_python(), ("4,5".into(), "0,1,-1,-1,2,3,-1,-1".into()));
        assert!(!ButtonConfig::from_python("-1", "").is_set());
    }

    #[test]
    fn setup_then_use() {
        let mut h = ButtonHandler::default();
        h.start_setup();
        // toggle = buttons 4 + 5 held together
        assert!(h.handle(4, true, false).is_empty());
        assert!(h.handle(5, true, false).is_empty());
        assert!(h.handle(4, false, false).is_empty());
        assert_eq!(h.handle(5, false, false), [Action::SetupStep(1)]);
        for (i, b) in [0u16, 1, 2, 3, 100, 101, 102, 103].into_iter().enumerate() {
            let r = h.handle(b, true, false);
            if i < 7 {
                assert_eq!(r, [Action::SetupStep(i + 2)]);
            } else {
                assert!(matches!(r[0], Action::SetupDone(_)));
            }
        }
        assert_eq!(h.setup_step(), None);

        // Disabled: nothing happens.
        assert!(h.handle(4, true, false).is_empty());
        h.handle(4, false, false);
        // Not grabbed yet: range buttons do nothing.
        assert!(h.handle(0, true, true).is_empty());
        h.handle(4, true, true);
        assert_eq!(h.handle(5, true, true), [Action::Grab(true)]);
        // Range buttons don't fire while the toggles are held.
        assert!(h.handle(0, true, true).is_empty());
        h.handle(4, false, true);
        h.handle(5, false, true);
        assert_eq!(h.handle(1, true, true), [Action::SetRange(360)]);
        assert_eq!(h.handle(101, true, true), [Action::AddRange(-10)]);
        h.handle(4, true, true);
        assert_eq!(h.handle(5, true, true), [Action::Grab(false)]);
    }

    #[test]
    fn range_is_clamped() {
        assert_eq!(add_range(900, 90, 900), 900);
        assert_eq!(add_range(50, -90, 900), 40);
        assert_eq!(add_range(540, 10, 1080), 550);
    }
}
