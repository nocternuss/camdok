//! Choices for the Dock's cards and the island: player, usage, clock.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerStyle {
    /// A compact card: round artwork, progress and controls in one row.
    Card,
    #[default]
    #[serde(other)]
    Classic,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UsageGrouping {
    /// One capsule for each AI.
    Capsules,
    /// One capsule for all of them.
    #[default]
    #[serde(other)]
    Together,
}

/// Tabs of the notch panel that can be turned off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotchTab {
    Sites,
    Notifications,
    Clipboard,
    Tools,
    Controls,
    Shortcuts,
    Devices,
    /// From a newer version.
    #[serde(other)]
    Unknown,
}

/// Things in the menu bar that can be left out. The microphone and camera
/// signs are not among them: they tell that something is listening.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BarItem {
    AppName,
    Clock,
    ControlCenter,
    Search,
    Bluetooth,
    Network,
    Sound,
    Battery,
    InputLanguage,
    TrayIcons,
    HiddenIcons,
    TaskView,
    Widgets,
    /// From a newer version.
    #[serde(other)]
    Unknown,
}

/// What the Dock's clock is drawn on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockClockStyle {
    Black,
    White,
    /// The Dock's own glass under a quiet, colourless tint.
    #[default]
    #[serde(other)]
    Glass,
}

/// How the Dock's clock counts the hours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClockHours {
    #[serde(rename = "12")]
    Twelve,
    #[serde(rename = "24")]
    TwentyFour,
    /// As Windows' regional format does.
    #[default]
    #[serde(rename = "auto", other)]
    Auto,
}

/// What the menu bar clock shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClockFormat {
    /// Weekday, date and time.
    #[default]
    Full,
    /// Weekday, day of the month and time.
    Day,
    Time,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UsageGauge {
    /// The percentage with its ring, without the logo.
    Ring,
    /// An outline around each AI's capsule that fills with its usage.
    Border,
    /// Logo and percentage, with a ring where there is room.
    #[default]
    #[serde(other)]
    Classic,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IslandPosition {
    Left,
    Center,
    Right,
    /// Where the style has always put it: the notch in the middle, the
    /// bubble by the status icons.
    #[default]
    #[serde(other)]
    Auto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IslandStyle {
    /// Compact rounded bubble placed next to the right-side status indicators.
    Bubble,
    /// Centered curved notch hanging from the top of the menu bar.
    #[default]
    #[serde(other)]
    Notch,
}
