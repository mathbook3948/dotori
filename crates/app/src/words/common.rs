use crate::window::identity;

/// Strings more than one window or the tray shows.
#[derive(Debug)]
pub(crate) struct Common {
    /// The onboarding window's title, naming the assistant.
    pub(crate) onboarding_title: fn() -> String,
    /// The browser window's title, naming the assistant.
    pub(crate) browser_title: fn() -> String,
    pub(crate) open_chat: &'static str,
    pub(crate) settings: &'static str,
    /// The tray's check item for starting dotori at login.
    pub(crate) start_at_login: &'static str,
    pub(crate) quit: &'static str,
    pub(crate) follow_system: &'static str,
    pub(crate) light: &'static str,
    pub(crate) dark: &'static str,
    pub(crate) language: &'static str,
    /// The tooltip of the eye in a password field while it shows dots.
    pub(crate) show_typed: &'static str,
    /// The tooltip of the eye while the field shows what was typed.
    pub(crate) hide_typed: &'static str,
    pub(crate) minimize: &'static str,
    pub(crate) maximize: &'static str,
    /// The tooltip of the maximize button while the window fills the screen.
    pub(crate) restore: &'static str,
    pub(crate) close: &'static str,
    /// The tooltip of a copy button.
    pub(crate) copy: &'static str,
    /// The tooltip of the button that opens an address in the browser.
    pub(crate) open_in_browser: &'static str,
    /// The name of the theme DESIGN.md calls by the given name.
    pub(crate) theme: fn(&str) -> &'static str,
}

pub(crate) const KOREAN: Common = Common {
    onboarding_title: || format!("{} 시작하기", identity::name()),
    browser_title: || format!("{} 브라우저", identity::name()),
    open_chat: "대화창 열기",
    settings: "설정",
    start_at_login: "로그인할 때 시작",
    quit: "끝내기",
    follow_system: "시스템 따라",
    light: "밝게",
    dark: "어둡게",
    language: "언어",
    show_typed: "보기",
    hide_typed: "가리기",
    minimize: "최소화",
    maximize: "최대화",
    restore: "이전 크기로",
    close: "닫기",
    copy: "복사",
    open_in_browser: "브라우저에서 열기",
    theme: |name| match name {
        "acorn" => "도토리",
        "graphite" => "그래파이트",
        "paper" => "페이퍼",
        "forest" => "포레스트",
        "indigo" => "인디고",
        _ => "테마",
    },
};

pub(crate) const ENGLISH: Common = Common {
    onboarding_title: || format!("Welcome to {}", identity::name()),
    browser_title: || format!("{} browser", identity::name()),
    open_chat: "Open chat",
    settings: "Settings",
    start_at_login: "Start at login",
    quit: "Quit",
    follow_system: "Match system",
    light: "Light",
    dark: "Dark",
    language: "Language",
    show_typed: "Show",
    hide_typed: "Hide",
    minimize: "Minimize",
    maximize: "Maximize",
    restore: "Restore",
    close: "Close",
    copy: "Copy",
    open_in_browser: "Open in the browser",
    theme: |name| match name {
        "acorn" => "Acorn",
        "graphite" => "Graphite",
        "paper" => "Paper",
        "forest" => "Forest",
        "indigo" => "Indigo",
        _ => "Theme",
    },
};
