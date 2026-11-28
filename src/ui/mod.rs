pub mod library;
pub mod settings;
pub mod stats;
pub mod today;
pub mod widgets;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Today,
    Stats,
    Library,
    Settings,
}

impl Screen {
    pub const ALL: [Screen; 4] = [
        Screen::Today,
        Screen::Stats,
        Screen::Library,
        Screen::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Screen::Today => "Today",
            Screen::Stats => "Stats",
            Screen::Library => "Library",
            Screen::Settings => "Settings",
        }
    }
}
