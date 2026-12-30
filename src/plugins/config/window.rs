//! Shared grammar for :Window commands and the user's layout mappings.
use anyhow::{Context, Result, bail, ensure};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowAction {
    Focus(String),
    Left,
    Right,
    Up,
    Down,
    Next,
    Split,
    Vsplit,
    Width(i32),
    Height(i32),
    Pin(bool),
    Zoom,
    Close,
}

impl WindowAction {
    pub fn parse(input: &str) -> Result<Self> {
        let parts: Vec<_> = input.split_whitespace().collect();
        Ok(match parts.as_slice() {
            ["focus", "left"] => Self::Left,
            ["focus", "right"] => Self::Right,
            ["focus", "up"] => Self::Up,
            ["focus", "down"] => Self::Down,
            ["focus", "next"] => Self::Next,
            ["focus", name] => {
                super::dashboard_name(name).context("invalid window name")?;
                Self::Focus(name.to_string())
            }
            ["split"] => Self::Split,
            ["vsplit"] => Self::Vsplit,
            ["resize", axis @ ("width" | "height"), amount] => {
                let delta: i32 = amount
                    .parse()
                    .context("expected a signed number of cells")?;
                ensure!(
                    (1..=65535).contains(&delta.unsigned_abs()),
                    "resize by 1 to 65535 cells"
                );
                if *axis == "width" {
                    Self::Width(delta)
                } else {
                    Self::Height(delta)
                }
            }
            ["pin"] => Self::Pin(true),
            ["unpin"] => Self::Pin(false),
            ["zoom"] => Self::Zoom,
            ["close"] => Self::Close,
            ["resize", ..] => bail!("Use :Window resize width +4 or :Window resize height -2"),
            ["focus", ..] => bail!("Use :Window focus <name|left|right|up|down|next>"),
            _ => bail!("Use :Window focus, split, vsplit, resize, pin, unpin, zoom or close"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_and_unpin_act_on_the_focused_window() {
        assert_eq!(WindowAction::parse("pin").unwrap(), WindowAction::Pin(true));
        assert_eq!(
            WindowAction::parse("unpin").unwrap(),
            WindowAction::Pin(false)
        );
        assert!(WindowAction::parse("pin another").is_err());
        assert!(WindowAction::parse("unpin another").is_err());
    }

    #[test]
    fn window_commands_are_bounded_and_unambiguous() {
        for input in [
            "",
            "focus",
            "focus two words",
            "focus ../x",
            "split x",
            "resize width",
            "resize width 0",
            "resize height +65536",
            "resize x +5",
            "resize height -2 extra",
            "resize height 1.5",
            "close!",
            "zoom now",
            "resize height -2147483648",
        ] {
            assert!(WindowAction::parse(input).is_err(), "{input}");
        }
        assert_eq!(
            WindowAction::parse("focus log").unwrap(),
            WindowAction::Focus("log".into())
        );
        assert_eq!(
            WindowAction::parse("resize width +4").unwrap(),
            WindowAction::Width(4)
        );
        assert_eq!(
            WindowAction::parse("resize height -3").unwrap(),
            WindowAction::Height(-3)
        );
        assert_eq!(
            WindowAction::parse("focus left").unwrap(),
            WindowAction::Left
        );
        assert_eq!(WindowAction::parse("vsplit").unwrap(), WindowAction::Vsplit);
    }
}
