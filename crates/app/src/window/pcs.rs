//! The settings window's card for the owner's other PCs: an invite code to hand out and the PCs
//! linked so far. A PC joins only from the greeting, so two PCs already in use never merge their
//! memos by accident.

use std::thread;
use std::time::Duration;

use dotori_connectors::peer::Book;
use dotori_connectors::peer::Code;
use dotori_connectors::peer::Identity;
use dotori_connectors::peer::Invite;
use dotori_connectors::peer::Peer;
use dotori_connectors::peer::hub::JoinError;
use dotori_connectors::peer::hub::Seen;
use dotori_connectors::peer::hub::join;
use dotori_connectors::peer::now;
use gpui::App;
use gpui::ClipboardItem;
use gpui::Context;
use gpui::Entity;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::MouseButton;
use gpui::SharedString;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;
use tokio::sync::oneshot;

use crate::home::Home;
use crate::peers;
use crate::peers::Reach;
use crate::peers::Route;
use crate::settings::Settings;
use crate::window::input::TextInput;
use crate::window::parts::COPIED_FOR;
use crate::window::parts::MONO;
use crate::window::parts::PLUS_ICON;
use crate::window::parts::SCREEN_ICON;
use crate::window::parts::TRASH_ICON;
use crate::window::parts::copy_mark;
use crate::window::parts::prose;
use crate::window::surface::SurfaceExt;
use crate::window::surface::framed;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::words::words;

const INVITE_OPEN: u64 = 10 * 60;
const REFRESH: Duration = Duration::from_secs(2);

pub(crate) struct PcsView {
    home: Home,
    settings: Settings,
    pub(super) name: Entity<TextInput>,
    book: Book,
    seen: Seen,
    reaches: Vec<Reach>,
    via: Option<Route>,
    invite: Option<(String, u64)>,
    invited_at: Option<u64>,
    opened_by_code: bool,
    flips: Option<usize>,
    copied: bool,
    pub(super) note: Option<Result<SharedString, SharedString>>,
    _refresh: Task<()>,
    _uncopy: Option<Task<()>>,
}

impl PcsView {
    pub(crate) fn new(home: Home, settings: Settings, cx: &mut Context<Self>) -> Self {
        let refresh = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(REFRESH).await;
                if view.update(cx, |view, cx| view.reload(cx)).is_err() {
                    return;
                }
            }
        });
        let name = cx.new(|cx| {
            let mut input = TextInput::new(peers::unnamed(), cx);
            if let Some(name) = settings.pc.as_ref().and_then(|pc| pc.name.clone()) {
                input.set_text(&name, cx);
            }
            input
        });
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        let mut view = Self {
            reaches: peers::reaches(),
            via: None,
            name,
            home,
            settings,
            book: Book::default(),
            seen: Seen::default(),
            invite: None,
            invited_at: None,
            opened_by_code: false,
            flips: None,
            copied: false,
            note: None,
            _refresh: refresh,
            _uncopy: None,
        };
        view.reload(cx);
        view
    }

    #[cfg(test)]
    pub(super) fn shown_code(&self) -> Option<String> {
        self.invite.as_ref().map(|(code, _)| code.clone())
    }

    /// The name typed for this PC, or nothing when the field is empty.
    pub(crate) fn typed_name(&self, cx: &App) -> String {
        self.name.read(cx).text().trim().to_owned()
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let book = Book::load(&self.home.peers()).unwrap_or_default();
        let seen = std::fs::read_to_string(self.home.peers_seen())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if let Some((_, until)) = &self.invite
            && (*until <= now() || !self.home.invite().exists())
        {
            self.close_invite();
        }
        if let Some(at) = self.invited_at
            && let Some(joined) = book.peers.iter().find(|peer| {
                peer.since >= at && !self.book.peers.iter().any(|known| known.key == peer.key)
            })
        {
            self.invited_at = None;
            self.note = Some(Ok(SharedString::from((words().pcs.joined)(&shown_name(
                &joined.name,
                &joined.device,
            )))));
        }
        if book != self.book || seen != self.seen {
            self.book = book;
            self.seen = seen;
        }
        cx.notify();
    }

    fn make_invite(&mut self, cx: &mut Context<Self>) {
        match self.issue() {
            Ok(invite) => {
                cx.write_to_clipboard(ClipboardItem::new_string(invite.0.clone()));
                self.invite = Some(invite);
                self.note = None;
                self.show_copied(cx);
            }
            Err(error) => self.note = Some(Err(SharedString::from(error))),
        }
        cx.notify();
    }

    fn issue(&mut self) -> Result<(String, u64), String> {
        let identity = Identity::load_or_make(&self.home.peer_key())?;
        self.reaches = peers::reaches();
        let made = now();
        let until = made + INVITE_OPEN;
        let (_, secret) = Invite::make(&self.home.invite(), until)?;
        let code = Code {
            key: identity.public,
            secret,
            addresses: peers::offered(self.via, &self.reaches),
        };
        let was_off = !self.reachable();
        if let Err(error) = self.reach(true) {
            let _ = std::fs::remove_file(self.home.invite());
            return Err(error);
        }
        self.opened_by_code |= was_off;
        self.invited_at = Some(made);
        Ok((code.write(), until))
    }

    fn close_invite(&mut self) {
        self.invite = None;
        if std::mem::take(&mut self.opened_by_code)
            && let Err(error) = self.reach(false)
        {
            self.note = Some(Err(SharedString::from(error)));
        }
    }

    fn reachable(&self) -> bool {
        self.settings.reachable().is_some()
    }

    fn reach(&mut self, on: bool) -> Result<(), String> {
        let path = self.home.settings();
        let mut on_disk = Settings::load(&path)?;
        if on_disk.reachable().is_some() != on {
            let mut peers = on_disk.peers.take().unwrap_or_default();
            peers.off = !on;
            on_disk.peers = Some(peers);
            on_disk.save_parts(&path, &["peers"])?;
        }
        self.settings.peers = on_disk.peers;
        self.reaches = peers::reaches();
        Ok(())
    }

    fn choose_via(&mut self, route: Route, cx: &mut Context<Self>) {
        self.via = Some(route);
        if self.invite.is_some() {
            self.make_invite(cx);
        } else {
            cx.notify();
        }
    }

    fn set_reachable(&mut self, on: bool, cx: &mut Context<Self>) {
        self.flips = Some(self.flips.map_or(1, |flips| flips + 1));
        self.opened_by_code = false;
        match self.reach(on) {
            Ok(()) => self.note = None,
            Err(error) => self.note = Some(Err(SharedString::from(error))),
        }
        cx.notify();
    }

    fn revoke(&mut self, cx: &mut Context<Self>) {
        match std::fs::remove_file(self.home.invite()) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                self.note = Some(Err(SharedString::from(error.to_string())));
            }
            _ => self.close_invite(),
        }
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some((code, _)) = &self.invite {
            cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
            self.show_copied(cx);
        }
    }

    fn show_copied(&mut self, cx: &mut Context<Self>) {
        self.copied = true;
        self._uncopy = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = view.update(cx, |view, cx| {
                view.copied = false;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn remove(&mut self, key: String, cx: &mut Context<Self>) {
        let mut book = match Book::load(&self.home.peers()) {
            Ok(book) => book,
            Err(error) => {
                self.note = Some(Err(SharedString::from(error)));
                cx.notify();
                return;
            }
        };
        book.remove(&key, now());
        if let Err(error) = book.save(&self.home.peers()) {
            self.note = Some(Err(SharedString::from(error)));
        }
        self.reload(cx);
    }
}

/// Joins another PC from a window.
pub(crate) type Joiner =
    fn(&Home, &Settings, Code, Vec<String>) -> oneshot::Receiver<Result<Peer, JoinError>>;

/// Why typed words cannot join another PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unjoinable {
    UnreadableCode,
    NoAddress,
}

/// The code typed to join another PC and the addresses to try, or what is wrong with them. An
/// address typed wins over those in the code. A code still reads when a chat app broke it across
/// lines or put it in quotes.
pub(crate) fn join_target(code: &str, address: &str) -> Result<(Code, Vec<String>), Unjoinable> {
    let code = Code::read(&cleaned(code)).ok_or(Unjoinable::UnreadableCode)?;
    let address = address.trim();
    let addresses = if address.is_empty() {
        code.addresses.clone()
    } else {
        vec![address.to_owned()]
    };
    if addresses.is_empty() {
        return Err(Unjoinable::NoAddress);
    }
    Ok((code, addresses))
}

/// The link code on the clipboard, cleaned, when the clipboard holds one that reads.
pub(crate) fn copied_code(cx: &App) -> Option<String> {
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .map(|text| cleaned(&text))
        .filter(|text| Code::read(text).is_some())
}

/// `text` without what a chat app or a copy adds around a code: spaces, line breaks, quotes,
/// the angle brackets a link is wrapped in, and the brackets and marks a sentence ends it with.
pub(crate) fn cleaned(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter(|letter| !letter.is_whitespace() && !matches!(letter, '`' | '"' | '\'' | '<' | '>'))
        .collect();
    kept.trim_start_matches('(')
        .trim_end_matches(['.', ',', ';', ')'])
        .to_owned()
}

/// Joins the PC that handed out `code` on a thread of its own, since a window runs no async
/// runtime, and approves it in this PC's book.
pub(crate) fn join_in_background(
    home: &Home,
    settings: &Settings,
    code: Code,
    addresses: Vec<String>,
) -> oneshot::Receiver<Result<Peer, JoinError>> {
    let (done, result) = oneshot::channel();
    let prepared = Identity::load_or_make(&home.peer_key())
        .and_then(|identity| Ok((identity, peers::hello(home, settings)?)))
        .map_err(JoinError::Here);
    let book = home.peers();
    thread::spawn(move || {
        let joined = prepared.and_then(|(identity, hello)| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| JoinError::Here(error.to_string()))
                .and_then(|runtime| {
                    runtime.block_on(join(&identity, &hello, &code, &addresses, &book))
                })
        });
        let _ = done.send(joined);
    });
    result
}

/// What the windows call a PC: its name, or the start of its device id when it has none.
pub(crate) fn shown_name(name: &str, device: &str) -> String {
    if name.trim().is_empty() {
        format!("PC {}", device.get(..6).unwrap_or(device))
    } else {
        name.to_owned()
    }
}

impl PcsView {
    fn ways(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let words = &words().pcs;
        if self.reaches.is_empty() {
            return self.invite.is_none().then(|| {
                div()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(prose(words.reach_unknown))
            });
        }
        let choosing = self.reaches.len() > 1;
        let picked = peers::picked(self.via, &self.reaches);
        let mut ways = div().flex().flex_col().gap_1();
        for reach in &self.reaches {
            let (id, title, about) = match reach.route {
                Route::Tailscale => (
                    "via-tailscale",
                    words.tailscale_route,
                    words.tailscale_about,
                ),
                Route::Local => ("via-local", words.local_route, words.local_about),
            };
            let pick = reach.route;
            let chosen = picked == Some(pick);
            ways = ways.child(
                div()
                    .id(id)
                    .debug_selector(move || id.to_owned())
                    .flex()
                    .items_start()
                    .gap_3()
                    .px_3()
                    .py_2p5()
                    .rounded_lg()
                    .when(choosing && chosen, |way| way.raised(theme))
                    .when(choosing && !chosen, |way| {
                        way.hover(|way| way.bg(theme.bubble))
                    })
                    .when(choosing, |way| {
                        way.cursor_pointer()
                            .child(div().mt(px(2.)).child(radio(theme, chosen)))
                            .on_click(cx.listener(move |view, _, _, cx| view.choose_via(pick, cx)))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_none()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.text)
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .font_family(MONO)
                                            .text_xs()
                                            .text_color(theme.muted)
                                            .child(reach.address.clone()),
                                    ),
                            )
                            .child(div().text_xs().text_color(theme.muted).child(prose(about))),
                    ),
            );
        }
        Some(ways)
    }

    fn new_pc(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let words = &words().pcs;
        let panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_xl()
            .bg(theme.canvas);
        let ways = self.ways(theme, cx);
        let note = self.note.clone().map(|note| {
            let (color, soft, words) = match note {
                Ok(words) => (theme.ok, theme.ok_soft, words),
                Err(words) => (theme.danger, theme.danger_soft, words),
            };
            div()
                .px_3()
                .py_1p5()
                .rounded_lg()
                .bg(soft)
                .text_color(color)
                .text_xs()
                .child(prose(&words))
        });
        match &self.invite {
            None => panel
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted)
                        .child(prose(words.invite_about)),
                )
                .children(ways)
                .children(note)
                .child(
                    div().flex().child(
                        div()
                            .id("invite")
                            .debug_selector(|| "invite".to_owned())
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .pl_3()
                            .pr_4()
                            .py_1p5()
                            .rounded_md()
                            .cursor_pointer()
                            .main_button(theme)
                            .font_weight(FontWeight::SEMIBOLD)
                            .hover(|button| button.opacity(0.9))
                            .child(
                                svg()
                                    .path(PLUS_ICON)
                                    .flex_none()
                                    .size(px(14.))
                                    .text_color(theme.canvas),
                            )
                            .child(words.make_invite)
                            .on_click(cx.listener(|view, _, _, cx| view.make_invite(cx))),
                    ),
                ),
            Some((code, until)) => {
                let left = if self.reaches.is_empty() {
                    String::from(words.invite_without_address)
                } else {
                    (words.invite_left)(until.saturating_sub(now()).div_ceil(60))
                };
                panel
                    .child(
                        div()
                            .id("copy")
                            .debug_selector(|| "copy".to_owned())
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_3()
                            .py_2p5()
                            .rounded_lg()
                            .cursor_pointer()
                            .raised(theme)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(MONO)
                                    .text_xs()
                                    .text_color(theme.text)
                                    .child(code.clone()),
                            )
                            .child(copy_mark(theme, self.copied, 16.))
                            .on_click(cx.listener(|view, _, _, cx| view.copy(cx))),
                    )
                    .child(div().text_xs().text_color(theme.muted).child(prose(&left)))
                    .children(ways)
                    .children(note)
                    .child(
                        div().flex().child(
                            div()
                                .id("revoke")
                                .debug_selector(|| "revoke".to_owned())
                                .px_4()
                                .py_1p5()
                                .rounded_md()
                                .cursor_pointer()
                                .bg(theme.bubble)
                                .text_color(theme.text)
                                .font_weight(FontWeight::MEDIUM)
                                .hover(|button| button.bg(theme.selection))
                                .child(words.cancel_invite)
                                .on_click(cx.listener(|view, _, _, cx| view.revoke(cx))),
                        ),
                    )
            }
        }
    }

    fn linked(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let words = &words().pcs;
        let mut list = div().flex().flex_col();
        if self.book.peers.is_empty() {
            list = list.child(
                div()
                    .py_2()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(words.no_pcs),
            );
        }
        for peer in &self.book.peers {
            let seen = self.seen.peers.get(&peer.key);
            let linked = seen.is_some_and(|seen| seen.linked);
            let state = match seen {
                Some(seen) if seen.linked => String::from(words.connected),
                Some(seen) => (words.dropped)(now().saturating_sub(seen.at)),
                None => String::from(words.never_connected),
            };
            let name = shown_name(&peer.name, &peer.device);
            let key = peer.key.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("pc-{}", peer.key)))
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_2p5()
                    .child(
                        svg()
                            .path(SCREEN_ICON)
                            .flex_none()
                            .size(px(18.))
                            .text_color(if linked { theme.ok } else { theme.muted }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(FontWeight::MEDIUM).child(name))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .text_xs()
                                    .text_color(theme.muted)
                                    .child(
                                        div()
                                            .text_color(if linked { theme.ok } else { theme.muted })
                                            .child(state),
                                    )
                                    .children(
                                        peer.address
                                            .clone()
                                            .map(|address| div().font_family(MONO).child(address)),
                                    ),
                            ),
                    )
                    .child(
                        icon_button(
                            theme,
                            SharedString::from(format!("remove-{}", peer.key)),
                            trash(theme),
                            true,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| view.remove(key.clone(), cx))),
                    ),
            );
        }
        list
    }

    fn this_pc(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let words = &words().pcs;
        let name_row = row(
            theme,
            words.name_title,
            div().child(prose(words.name_hint)),
            div()
                .w(px(220.))
                .child(input_box(theme, window, cx, "pc-name", &self.name)),
        );
        let reach_row = row(
            theme,
            words.reach_title,
            div().child(prose(words.reach_about)),
            super::settings::switch(theme, "reach-switch", self.reachable(), self.flips)
                .on_click(cx.listener(|view, _, _, cx| view.set_reachable(!view.reachable(), cx))),
        );
        div()
            .flex()
            .flex_col()
            .child(name_row)
            .child(divider(theme))
            .child(reach_row)
    }
}

impl Render for PcsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let words = &words().pcs;
        let section = |title: &'static str, body: gpui::Div| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(body)
        };
        div()
            .flex()
            .flex_col()
            .gap_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(words.title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child((words.about)()),
                    ),
            )
            .child(section(words.new_pc_section, self.new_pc(&theme, cx)))
            .child(section(words.linked_section, self.linked(&theme, cx)))
            .child(section(
                words.this_pc_section,
                self.this_pc(&theme, window, cx),
            ))
    }
}

fn row(
    theme: &Theme,
    title: &'static str,
    about: gpui::Div,
    control: impl IntoElement,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_4()
        .py_3()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(about.text_xs().text_color(theme.muted)),
        )
        .child(div().flex_none().child(control))
}

fn divider(theme: &Theme) -> gpui::Div {
    div().h(px(1.)).bg(theme.line)
}

fn radio(theme: &Theme, on: bool) -> gpui::Div {
    div()
        .flex_none()
        .size(px(14.))
        .rounded_full()
        .when(on, |radio| {
            radio
                .border(px(4.))
                .border_color(theme.primary)
                .bg(theme.surface)
        })
        .when(!on, |radio| radio.bg(theme.bubble))
}

pub(super) fn icon_button(
    theme: &Theme,
    id: SharedString,
    mark: gpui::Svg,
    danger: bool,
) -> gpui::Stateful<gpui::Div> {
    let selector = id.to_string();
    div()
        .id(id)
        .debug_selector(move || selector.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(30.))
        .rounded_md()
        .cursor_pointer()
        .hover(move |button| {
            button.bg(if danger {
                theme.danger_soft
            } else {
                theme.bubble
            })
        })
        .child(mark)
}

fn trash(theme: &Theme) -> gpui::Svg {
    svg()
        .path(TRASH_ICON)
        .flex_none()
        .size(px(16.))
        .text_color(theme.muted)
}

fn input_box(
    theme: &Theme,
    window: &Window,
    cx: &App,
    id: &'static str,
    input: &Entity<TextInput>,
) -> impl IntoElement {
    let focus = input.focus_handle(cx);
    let ring =
        (focus.is_focused(window) && window.is_window_active()).then(|| theme.primary.into());
    let width = hairline(window);
    framed(
        ring,
        8. - width,
        width,
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .px_3()
            .py_2()
            .rounded(px(8. - width))
            .bg(theme.canvas)
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus);
                cx.stop_propagation();
            })
            .child(input.clone()),
    )
}
