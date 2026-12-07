//! The connectors the settings offer ready-made. Each one is a server dotori can already reach,
//! and the table says how it is reached and how the owner signs in. Only what the owner reads
//! about each one differs by language.

use crate::window::parts::CONTEXT7_ICON;
use crate::window::parts::FIRECRAWL_ICON;
use crate::window::parts::GITHUB_ICON;
use crate::window::parts::GOOGLE_ICON;
use crate::window::parts::KAKAO_ICON;
use crate::window::parts::NOTION_ICON;
use crate::window::parts::TODOIST_ICON;

/// How a connector is reached.
#[derive(Debug)]
pub(crate) enum Via {
    /// One server at a Streamable HTTP address.
    Address(&'static str),
    /// Several servers under one sign-in, each by the name its tools carry after the
    /// connector's, with its address.
    Parts(&'static [(&'static str, &'static str)]),
}

/// How the owner signs in to a connector.
#[derive(Debug)]
pub(crate) enum SignIn {
    /// With a token the owner makes at `page`.
    Token { page: &'static str },
    /// In the browser, with a client dotori registers with the server itself.
    Registers,
    /// In the browser, with a client the owner makes at `page` because the server registers
    /// none, asking for `scope`.
    OwnClient {
        page: &'static str,
        scope: &'static str,
    },
}

/// One connector the settings offers before the owner adds one of their own.
#[derive(Debug)]
pub(crate) struct Preset {
    /// The name the relay gets, which prefixes each of its tools.
    pub(crate) name: &'static str,
    /// What the owner sees.
    pub(crate) title: &'static str,
    pub(crate) via: Via,
    pub(crate) sign_in: SignIn,
    /// The mark drawn beside it.
    pub(crate) icon: &'static str,
    /// Whether the form starts with every call waiting for the owner, for a server that lets it
    /// act for the owner or toward others.
    pub(crate) asks: bool,
}

pub(crate) const PRESETS: [Preset; 7] = [
    Preset {
        name: "google",
        title: "Google",
        via: Via::Parts(&[
            ("gmail", "https://gmailmcp.googleapis.com/mcp/v1"),
            ("calendar", "https://calendarmcp.googleapis.com/mcp/v1"),
            ("drive", "https://drivemcp.googleapis.com/mcp/v1"),
            ("docs", "https://docsmcp.googleapis.com/mcp/v1"),
            ("sheets", "https://sheetsmcp.googleapis.com/mcp/v1"),
            ("slides", "https://slidesmcp.googleapis.com/mcp/v1"),
            ("tasks", "https://tasksmcp.googleapis.com/mcp/v1"),
            ("people", "https://people.googleapis.com/mcp/v1"),
        ]),
        sign_in: SignIn::OwnClient {
            page: "https://console.cloud.google.com/auth/clients",
            scope: "https://www.googleapis.com/auth/gmail.modify https://www.googleapis.com/auth/gmail.settings.basic https://www.googleapis.com/auth/calendar https://www.googleapis.com/auth/drive https://www.googleapis.com/auth/tasks https://www.googleapis.com/auth/contacts.readonly https://www.googleapis.com/auth/userinfo.profile",
        },
        icon: GOOGLE_ICON,
        asks: true,
    },
    Preset {
        name: "kakao",
        title: "Kakao PlayMCP",
        via: Via::Address("https://playmcp.kakao.com/mcp"),
        sign_in: SignIn::Registers,
        icon: KAKAO_ICON,
        asks: true,
    },
    Preset {
        name: "notion",
        title: "Notion",
        via: Via::Address("https://mcp.notion.com/mcp"),
        sign_in: SignIn::Registers,
        icon: NOTION_ICON,
        asks: true,
    },
    Preset {
        name: "todoist",
        title: "Todoist",
        via: Via::Address("https://ai.todoist.net/mcp"),
        sign_in: SignIn::Registers,
        icon: TODOIST_ICON,
        asks: false,
    },
    Preset {
        name: "github",
        title: "GitHub",
        via: Via::Address("https://api.githubcopilot.com/mcp/"),
        sign_in: SignIn::Token {
            page: "https://github.com/settings/tokens",
        },
        icon: GITHUB_ICON,
        asks: true,
    },
    Preset {
        name: "firecrawl",
        title: "Firecrawl",
        via: Via::Address("https://mcp.firecrawl.dev/v2/mcp"),
        sign_in: SignIn::Token {
            page: "https://www.firecrawl.dev/app/api-keys",
        },
        icon: FIRECRAWL_ICON,
        asks: false,
    },
    Preset {
        name: "context7",
        title: "Context7",
        via: Via::Address("https://mcp.context7.com/mcp"),
        sign_in: SignIn::Token {
            page: "https://context7.com/dashboard",
        },
        icon: CONTEXT7_ICON,
        asks: false,
    },
];

/// What each connector of `PRESETS` does, in the same order.
pub(crate) type Abouts = [&'static str; PRESETS.len()];

pub(crate) const KOREAN: Abouts = [
    "Gmail, 캘린더, 드라이브, 문서, 시트, 슬라이드, 할 일, 연락처를 다뤄요.",
    "PlayMCP 도구함의 도구를 써요.",
    "페이지와 데이터베이스를 읽고 써요.",
    "할 일을 보고 정리해요.",
    "저장소와 이슈, 풀 리퀘스트를 다뤄요.",
    "웹 페이지를 읽고 찾아요.",
    "라이브러리 문서를 찾아요.",
];

pub(crate) const ENGLISH: Abouts = [
    "Work with Gmail, Calendar, Drive, Docs, Sheets, Slides, Tasks and Contacts.",
    "Use the tools in your PlayMCP toolbox.",
    "Read and write pages and databases.",
    "View and organize your tasks.",
    "Work with repositories, issues and pull requests.",
    "Read and search web pages.",
    "Look up library docs.",
];
