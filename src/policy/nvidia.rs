//! What NVIDIA App sets for a game, so that Victus does not work against it. Read only.

const VSYNC_ON: u32 = 0x4781_4940;
const POWER_MAX: u32 = 1;

/// The goal of a session: the one you chose, unless NVIDIA App stops the game earlier. Without a
/// choice it is NVIDIA App's limit, so that the two never pull apart.
pub fn goal(chosen: Option<u32>, limit: Option<u32>, default: u32) -> u32 {
    match (chosen, limit) {
        (Some(c), Some(l)) => c.min(l),
        (c, l) => c.or(l).unwrap_or(default),
    }
}

/// The driver settings of one game: its own, or the global ones it follows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Nvidia {
    /// Max Frame Rate. None is off.
    pub fps: Option<u32>,
    pub vsync_on: bool,
    pub power_max: bool,
}
impl Nvidia {
    /// From the driver's raw values. None is a setting left at its default.
    pub fn new(fps: Option<u32>, vsync: Option<u32>, power: Option<u32>) -> Self {
        Self {
            // The driver accepts 20 to 1000. Anything else is off or a form this program does not know.
            fps: fps.filter(|f| (20..=1000).contains(f)),
            vsync_on: vsync == Some(VSYNC_ON),
            power_max: power == Some(POWER_MAX),
        }
    }
    /// The one line worth knowing about the game, and whether it works against the goal.
    pub fn note(self, goal: u32) -> (String, bool) {
        match self.fps {
            Some(f) if f < goal => (format!("NVIDIA App limits this game to {f} FPS, so Victus follows that instead of {goal}."), true),
            _ if self.vsync_on => ("NVIDIA App forces VSync here. Frames can be uneven when the goal is below the screen rate.".into(), true),
            _ if self.power_max => ("NVIDIA App keeps the GPU at maximum performance here, which adds heat.".into(), true),
            Some(f) => (format!("NVIDIA App limits this game to {f} FPS. That fits the goal."), false),
            None => ("NVIDIA App sets no FPS limit for this game.".into(), false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::goal;

    #[test]
    fn the_goal_never_works_against_nvidia_app() {
        assert_eq!(goal(None, None, 120), 120);
        assert_eq!(goal(None, Some(144), 120), 144);
        assert_eq!(goal(None, Some(60), 120), 60);
        assert_eq!(goal(Some(90), Some(120), 120), 90);
        assert_eq!(goal(Some(120), Some(60), 120), 60);
        assert_eq!(goal(Some(100), None, 120), 100);
    }
}
