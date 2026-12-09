//! The connectors the settings offer ready-made. Each one is a server dotori can already reach,
//! and the table says how it is reached and how the owner signs in. Only what the owner reads
//! about each one differs by language.

use crate::window::parts::AIRTABLE_ICON;
use crate::window::parts::ATLASSIAN_ICON;
use crate::window::parts::CALENDLY_ICON;
use crate::window::parts::CONTEXT7_ICON;
use crate::window::parts::EXA_ICON;
use crate::window::parts::FIRECRAWL_ICON;
use crate::window::parts::GITHUB_ICON;
use crate::window::parts::KAKAO_ICON;
use crate::window::parts::LINEAR_ICON;
use crate::window::parts::MIRO_ICON;
use crate::window::parts::MONDAY_ICON;
use crate::window::parts::NOTION_ICON;
use crate::window::parts::TODOIST_ICON;
use crate::window::parts::ZAPIER_ICON;

/// How the owner signs in to a connector.
#[derive(Debug)]
pub(crate) enum SignIn {
    /// With a token the owner makes at `page`.
    Token { page: &'static str },
    /// In the browser, with a client dotori registers with the server itself.
    Registers,
}

/// One connector the settings offers before the owner adds one of their own.
#[derive(Debug)]
pub(crate) struct Preset {
    /// The name the relay gets, which prefixes each of its tools.
    pub(crate) name: &'static str,
    /// What the owner sees.
    pub(crate) title: &'static str,
    /// The Streamable HTTP address of its server.
    pub(crate) address: &'static str,
    pub(crate) sign_in: SignIn,
    /// The mark drawn beside it.
    pub(crate) icon: &'static str,
    /// Whether the form starts with every call waiting for the owner, for a server that lets it
    /// act for the owner or toward others.
    pub(crate) asks: bool,
}

pub(crate) const PRESETS: [Preset; 14] = [
    Preset {
        name: "kakao",
        title: "Kakao PlayMCP",
        address: "https://playmcp.kakao.com/mcp",
        sign_in: SignIn::Registers,
        icon: KAKAO_ICON,
        asks: true,
    },
    Preset {
        name: "notion",
        title: "Notion",
        address: "https://mcp.notion.com/mcp",
        sign_in: SignIn::Registers,
        icon: NOTION_ICON,
        asks: true,
    },
    Preset {
        name: "todoist",
        title: "Todoist",
        address: "https://ai.todoist.net/mcp",
        sign_in: SignIn::Registers,
        icon: TODOIST_ICON,
        asks: false,
    },
    Preset {
        name: "linear",
        title: "Linear",
        address: "https://mcp.linear.app/mcp",
        sign_in: SignIn::Registers,
        icon: LINEAR_ICON,
        asks: true,
    },
    Preset {
        name: "atlassian",
        title: "Atlassian",
        address: "https://mcp.atlassian.com/v2/mcp",
        sign_in: SignIn::Registers,
        icon: ATLASSIAN_ICON,
        asks: true,
    },
    Preset {
        name: "calendly",
        title: "Calendly",
        address: "https://mcp.calendly.com",
        sign_in: SignIn::Registers,
        icon: CALENDLY_ICON,
        asks: true,
    },
    Preset {
        name: "airtable",
        title: "Airtable",
        address: "https://mcp.airtable.com/mcp",
        sign_in: SignIn::Registers,
        icon: AIRTABLE_ICON,
        asks: true,
    },
    Preset {
        name: "monday",
        title: "monday.com",
        address: "https://mcp.monday.com/mcp",
        sign_in: SignIn::Registers,
        icon: MONDAY_ICON,
        asks: true,
    },
    Preset {
        name: "miro",
        title: "Miro",
        address: "https://mcp.miro.com",
        sign_in: SignIn::Registers,
        icon: MIRO_ICON,
        asks: true,
    },
    Preset {
        name: "zapier",
        title: "Zapier",
        address: "https://mcp.zapier.com/api/v1/connect",
        sign_in: SignIn::Token {
            page: "https://mcp.zapier.com",
        },
        icon: ZAPIER_ICON,
        asks: true,
    },
    Preset {
        name: "github",
        title: "GitHub",
        address: "https://api.githubcopilot.com/mcp/",
        sign_in: SignIn::Token {
            page: "https://github.com/settings/tokens",
        },
        icon: GITHUB_ICON,
        asks: true,
    },
    Preset {
        name: "exa",
        title: "Exa",
        address: "https://mcp.exa.ai/mcp",
        sign_in: SignIn::Registers,
        icon: EXA_ICON,
        asks: false,
    },
    Preset {
        name: "firecrawl",
        title: "Firecrawl",
        address: "https://mcp.firecrawl.dev/v2/mcp",
        sign_in: SignIn::Token {
            page: "https://www.firecrawl.dev/app/api-keys",
        },
        icon: FIRECRAWL_ICON,
        asks: false,
    },
    Preset {
        name: "context7",
        title: "Context7",
        address: "https://mcp.context7.com/mcp",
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
    "PlayMCP 도구함의 도구를 써요.",
    "페이지와 데이터베이스를 읽고 써요.",
    "할 일을 보고 정리해요.",
    "이슈와 프로젝트를 다뤄요.",
    "Jira 이슈와 Confluence 문서를 다뤄요.",
    "일정과 예약을 보고 잡아요.",
    "베이스의 표를 읽고 써요.",
    "보드와 항목을 다뤄요.",
    "보드를 읽고 그려요.",
    "Zapier에 연결한 앱을 써요.",
    "저장소와 이슈, 풀 리퀘스트를 다뤄요.",
    "웹을 찾고 찾은 페이지를 읽어요.",
    "웹 페이지를 읽고 찾아요.",
    "라이브러리 문서를 찾아요.",
];

pub(crate) const ENGLISH: Abouts = [
    "Use the tools in your PlayMCP toolbox.",
    "Read and write pages and databases.",
    "View and organize your tasks.",
    "Work with issues and projects.",
    "Work with Jira issues and Confluence pages.",
    "View and book meetings.",
    "Read and write your bases.",
    "Work with boards and items.",
    "Read and draw on boards.",
    "Use the apps you connected in Zapier.",
    "Work with repositories, issues and pull requests.",
    "Search the web and read what it finds.",
    "Read and search web pages.",
    "Look up library docs.",
];
