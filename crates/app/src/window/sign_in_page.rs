//! The pages the browser shows when it comes back from signing in to a connector. They are
//! drawn like the windows: the chosen theme in the chosen look, Kakao Small Sans, and the
//! owner's language only.

use std::borrow::Cow;
use std::sync::Arc;

use dotori_mcp::oauth::PageFile;
use dotori_mcp::oauth::Pages;

use crate::language;
use crate::window::parts::css;
use crate::window::theme::Look;
use crate::window::theme::Theme;
use crate::window::theme::chosen;
use crate::window::themes::THEMES;
use crate::words::words;

const REGULAR: &str = "/font/regular.ttf";
const BOLD: &str = "/font/bold.ttf";
const CLOSE_AFTER_MS: u32 = 1200;

/// The pages for a sign-in that starts now.
pub(crate) fn pages() -> Arc<Pages> {
    let (index, look) = chosen();
    let (_, light, dark) = THEMES[index];
    let said = &words().settings;
    Arc::new(Pages {
        came_back: page(
            look,
            (&light, &dark),
            said.sign_in_page_done,
            said.sign_in_page_done_more,
            true,
        ),
        went_wrong: page(
            look,
            (&light, &dark),
            said.sign_in_page_failed,
            said.sign_in_page_failed_more,
            false,
        ),
        files: vec![
            PageFile {
                path: REGULAR,
                content_type: "font/ttf",
                bytes: Cow::Borrowed(include_bytes!("../../fonts/KakaoSmallSans-Regular.ttf")),
            },
            PageFile {
                path: BOLD,
                content_type: "font/ttf",
                bytes: Cow::Borrowed(include_bytes!("../../fonts/KakaoSmallSans-Bold.ttf")),
            },
        ],
    })
}

fn rgba(color: gpui::Rgba) -> String {
    format!(
        "rgba({:.0},{:.0},{:.0},{:.3})",
        color.r * 255.,
        color.g * 255.,
        color.b * 255.,
        color.a
    )
}

fn colors(theme: &Theme, dark: bool) -> String {
    let (near, far) = if dark { (0.35, 0.25) } else { (0.05, 0.05) };
    format!(
        "--canvas:{};--surface:{};--text:{};--muted:{};--rim:{};\
         --shadow:0 1px 2px rgba(0,0,0,{near}),0 4px 14px rgba(0,0,0,{far});--rim-width:{};",
        css(theme.canvas),
        css(theme.surface),
        css(theme.text),
        css(theme.muted),
        rgba(theme.rim),
        if dark { "1px" } else { "0" },
    )
}

fn page(
    look: Look,
    (light, dark): (&Theme, &Theme),
    title: &str,
    more: &str,
    closes: bool,
) -> String {
    let light_colors = colors(light, false);
    let dark_colors = colors(dark, true);
    let palette = match look {
        Look::Light => format!(":root{{{light_colors}}}"),
        Look::Dark => format!(":root{{{dark_colors}}}"),
        Look::System => format!(
            ":root{{{light_colors}}}@media (prefers-color-scheme:dark){{:root{{{dark_colors}}}}}"
        ),
    };
    let close = if closes {
        format!("<script>setTimeout(function(){{window.close()}},{CLOSE_AFTER_MS})</script>")
    } else {
        String::new()
    };
    format!(
        "<!doctype html><html lang={lang}><meta charset=utf-8>\
<meta name=viewport content=\"width=device-width,initial-scale=1\"><title>{title}</title><style>\
@font-face{{font-family:Kakao Small Sans;src:url({REGULAR})}}\
@font-face{{font-family:Kakao Small Sans;font-weight:600 700;src:url({BOLD})}}\
{palette}\
*{{margin:0;box-sizing:border-box}}\
html,body{{height:100%}}\
body{{display:flex;align-items:center;justify-content:center;padding:20px;background:var(--canvas);\
color:var(--text);font-family:Kakao Small Sans,system-ui,sans-serif;font-feature-settings:\"liga\" 0;\
word-break:keep-all;-webkit-font-smoothing:antialiased}}\
main{{width:100%;max-width:400px;padding:32px;border-radius:16px;background:var(--surface);\
border-top:var(--rim-width) solid var(--rim);box-shadow:var(--shadow);text-align:center}}\
h1{{font-size:22px;line-height:30px;font-weight:600}}\
p{{margin-top:8px;font-size:14px;line-height:22px;color:var(--muted)}}\
</style><main><h1>{title}</h1><p>{more}</p></main>{close}</html>",
        lang = language::chosen().code(),
    )
}

#[cfg(test)]
#[path = "sign_in_page.test.rs"]
mod tests;
