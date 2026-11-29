//! The connectors the settings offer ready-made, in each language. Each one is a server dotori
//! can already reach: `url` is its Streamable HTTP address, and `token` says where the owner makes
//! the token it takes, or `None` when the server needs none.

use crate::window::parts::CONTEXT7_ICON;
use crate::window::parts::DEEPWIKI_ICON;
use crate::window::parts::FIRECRAWL_ICON;
use crate::window::parts::GITHUB_ICON;

/// One connector the settings offers before the owner adds one of their own.
#[derive(Debug)]
pub(crate) struct Preset {
    /// The name the relay gets, which prefixes each of its tools.
    pub(crate) name: &'static str,
    /// What the owner sees.
    pub(crate) title: &'static str,
    pub(crate) about: &'static str,
    pub(crate) url: &'static str,
    /// The mark drawn beside it.
    pub(crate) icon: &'static str,
    /// Where the owner makes the token, or `None` when the server needs none.
    pub(crate) token: Option<&'static str>,
}

pub(crate) const KOREAN: [Preset; 4] = [
    Preset {
        name: "github",
        title: "GitHub",
        about: "저장소와 이슈, 풀 리퀘스트를 다뤄요.",
        url: "https://api.githubcopilot.com/mcp/",
        icon: GITHUB_ICON,
        token: Some("github.com/settings/tokens에서 만들어요."),
    },
    Preset {
        name: "firecrawl",
        title: "Firecrawl",
        about: "웹 페이지를 읽고 찾아요.",
        url: "https://mcp.firecrawl.dev/v2/mcp",
        icon: FIRECRAWL_ICON,
        token: Some("firecrawl.dev에서 만들어요."),
    },
    Preset {
        name: "context7",
        title: "Context7",
        about: "라이브러리 문서를 찾아요.",
        url: "https://mcp.context7.com/mcp",
        icon: CONTEXT7_ICON,
        token: Some("context7.com/dashboard에서 만들어요."),
    },
    Preset {
        name: "deepwiki",
        title: "DeepWiki",
        about: "공개 저장소를 설명해요.",
        url: "https://mcp.deepwiki.com/mcp",
        icon: DEEPWIKI_ICON,
        token: None,
    },
];

pub(crate) const ENGLISH: [Preset; 4] = [
    Preset {
        name: "github",
        title: "GitHub",
        about: "Work with repositories, issues and pull requests.",
        url: "https://api.githubcopilot.com/mcp/",
        icon: GITHUB_ICON,
        token: Some("Make one at github.com/settings/tokens."),
    },
    Preset {
        name: "firecrawl",
        title: "Firecrawl",
        about: "Read and search web pages.",
        url: "https://mcp.firecrawl.dev/v2/mcp",
        icon: FIRECRAWL_ICON,
        token: Some("Make one at firecrawl.dev."),
    },
    Preset {
        name: "context7",
        title: "Context7",
        about: "Look up library docs.",
        url: "https://mcp.context7.com/mcp",
        icon: CONTEXT7_ICON,
        token: Some("Make one at context7.com/dashboard."),
    },
    Preset {
        name: "deepwiki",
        title: "DeepWiki",
        about: "Explain public repositories.",
        url: "https://mcp.deepwiki.com/mcp",
        icon: DEEPWIKI_ICON,
        token: None,
    },
];
