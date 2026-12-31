use dotori_connectors::peer::hub::LinkState;
use dotori_connectors::peer::now;
use gpui::App;
use gpui::Context;
use gpui::Entity;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::MouseButton;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::joining::shown_name;
use crate::pc_store::Web;
use crate::peers;
use crate::peers::Route;
use crate::window::focus::TabStopExt;
use crate::window::form;
use crate::window::icons::GLOBE_ICON;
use crate::window::icons::SCREEN_ICON;
use crate::window::input::TextInput;
use crate::window::parts::MONO;
use crate::window::parts::Value;
use crate::window::parts::prose;
use crate::window::parts::value_field;
use crate::window::qr;
use crate::window::settings::segment;
use crate::window::settings::track;
use crate::window::spaced;
use crate::window::surface::Outline;
use crate::window::surface::SurfaceExt;
use crate::window::surface::framed;
use crate::window::surface::hairline;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Mark;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::window::tokens::QR_BESIDE;
use crate::words::words;

use super::Guest;
use super::INVITE;
use super::PcsView;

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

fn input_box(
    theme: &Theme,
    window: &Window,
    cx: &App,
    id: &'static str,
    input: &Entity<TextInput>,
) -> impl IntoElement {
    let focus = input.focus_handle(cx);
    let width = hairline(window);
    framed(
        theme,
        Outline::Clear,
        8. - width,
        width,
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .px_3()
            .py_2()
            .rounded(px(8.) - px(width))
            .bg(theme.canvas)
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
                cx.stop_propagation();
            })
            .child(input.clone()),
    )
}

impl PcsView {
    fn ways(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let words = &words().pcs;
        if self.reaches.is_empty() {
            return None;
        }
        let choosing = self.reaches.len() > 1;
        let picked = peers::picked(self.via, &self.reaches);
        let mut ways = div().flex().flex_col().gap_1();
        for reach in &self.reaches {
            let (id, title) = match reach.route {
                Route::Tailscale => ("via-tailscale", words.tailscale_route),
                Route::Local => ("via-local", words.local_route),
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
                            .in_tab_order(theme)
                            .on_click(cx.listener(move |view, _, _, cx| view.choose_via(pick, cx)))
                    })
                    .child(
                        div().flex().flex_col().flex_1().min_w_0().gap_0p5().child(
                            spaced::wrapping()
                                .items_center()
                                .gap_x_2()
                                .gap_y_0p5()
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
                        ),
                    ),
            );
        }
        Some(ways)
    }

    fn guests(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let words = &words().pcs;
        let chosen = self.guest();
        let options = [
            (Guest::App, "guest-app", words.for_app),
            (Guest::Browser, "guest-browser", words.for_browser),
        ]
        .map(|(guest, id, label)| {
            let label = SharedString::new_static(label);
            let option = segment(theme, id.to_owned(), label.clone(), guest == chosen)
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| view.choose_guest(guest, cx)));
            (label, option)
        });
        track(
            theme,
            window,
            ("guest", self.guest_slid),
            chosen as usize,
            options.into(),
        )
    }

    pub(super) fn new_device(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let words = &words().pcs;
        let panel = div().p_4().rounded_xl().bg(theme.canvas);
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
            None => note,
            Some((code, until)) => {
                let minutes = until.saturating_sub(now()).div_ceil(60);
                let left = match self.guest() {
                    Guest::App if self.reaches.is_empty() => {
                        String::from(words.invite_without_address)
                    }
                    Guest::App => (words.invite_left)(minutes),
                    Guest::Browser => (words.link_left)(minutes),
                };
                let beside = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .flex_basis(px(QR_BESIDE))
                    .min_w_0()
                    .gap_3()
                    .children(self.picks_guest().then(|| self.guests(theme, window, cx)))
                    .child(value_field(
                        theme,
                        Value {
                            id: INVITE,
                            text: code.expose(),
                            shown: None,
                            opens: None,
                            mono: true,
                        },
                        (&self.copied, |view: &mut Self| &mut view.copied),
                        cx,
                    ))
                    .child(
                        div()
                            .px_3()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(prose(&left)),
                    )
                    .children(self.ways(theme, cx))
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
                                .in_tab_order(theme)
                                .on_click(cx.listener(|view, _, _, cx| view.revoke(cx))),
                        ),
                    );
                Some(
                    panel.child(
                        spaced::wrapping()
                            .items_start()
                            .gap_5()
                            .children(qr::picture(theme, code.expose()))
                            .child(beside),
                    ),
                )
            }
        }
    }

    pub(super) fn linked(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let removal = &words().removals.device;
        let words = &words().pcs;
        if self.book.peers.is_empty() {
            return form::empty(theme, words.no_devices);
        }
        let columns = [
            Column {
                name: words.device_column,
                width: Width::Share(0.5),
            },
            Column {
                name: words.state_column,
                width: Width::Rest,
            },
        ];
        let rows = self
            .book
            .peers
            .iter()
            .map(|peer| {
                let seen = self.seen.peers.get(&peer.public_key);
                let (state, color) = match seen {
                    Some(seen) => match seen.state {
                        LinkState::Linked => match &seen.via {
                            Some(via) => ((words.connected_through)(&self.name_of(via)), theme.ok),
                            None => (String::from(words.connected), theme.ok),
                        },
                        LinkState::Dropped => {
                            ((words.dropped)(now().saturating_sub(seen.at)), theme.muted)
                        }
                        LinkState::OtherVersion => {
                            (String::from(words.other_version), theme.danger)
                        }
                    },
                    None => (String::from(words.never_connected), theme.muted),
                };
                let name = shown_name(&peer.name, &peer.device);
                let key = peer.public_key.clone();
                let remove = table::remove(
                    theme,
                    SharedString::from(format!("remove-{key}")),
                    removal,
                    name.clone(),
                    cx,
                    move |view: &mut Self, cx| view.remove(&key, cx),
                );
                Row::new(
                    peer.public_key.clone(),
                    vec![
                        table::named(
                            theme,
                            &Mark::Icon(if peers::is_browser(peer) {
                                GLOBE_ICON
                            } else {
                                SCREEN_ICON
                            }),
                            &name,
                            peer.address.as_deref().unwrap_or_default(),
                        ),
                        table::said(state, color),
                    ],
                )
                .removed_by(remove)
            })
            .collect();
        table(theme, &columns, rows)
    }

    fn web_note(&self) -> Option<form::Note> {
        let words = &words().pcs;
        let said = |id: &'static str, said: &'static str| {
            div()
                .debug_selector(move || String::from(id))
                .child(prose(said))
        };
        match self.web {
            _ if !self.opens_to_browsers() => None,
            Web::Open if self.reaches.is_empty() => {
                Some(form::warn(said("web-nowhere", words.web_nowhere)))
            }
            Web::Open => None,
            Web::Waiting => Some(form::about(said("web-waiting", words.web_waiting))),
            Web::Failed => Some(form::warn(said("web-failed", words.web_failed))),
        }
    }

    pub(super) fn this_pc(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let words = &words().pcs;
        let name_row = form::row(
            theme,
            words.name_title,
            input_box(theme, window, cx, "pc-name", &self.name),
            [form::about(prose(words.name_hint))],
        );
        let reach_row = form::row_beside(
            theme,
            words.reach_title,
            super::super::settings::switch(theme, "reach-switch", self.reachable(), self.flips)
                .in_tab_order(theme)
                .on_click(cx.listener(|view, _, _, cx| view.set_reachable(!view.reachable(), cx))),
            [],
        );
        let web_row = form::row_beside(
            theme,
            words.web_title,
            super::super::settings::switch(
                theme,
                "web-switch",
                self.opens_to_browsers(),
                self.web_flips,
            )
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, _, cx| {
                view.set_browsers(!view.opens_to_browsers(), cx);
            })),
            self.web_note(),
        );
        let address_row = self.web_reach().map(|reach| {
            form::row(
                theme,
                words.web_address,
                value_field(
                    theme,
                    Value {
                        id: "web-address",
                        text: &format!("http://{}", reach.address),
                        shown: None,
                        opens: None,
                        mono: true,
                    },
                    (&self.copied, |view: &mut Self| &mut view.copied),
                    cx,
                ),
                (reach.route == Route::Local).then(|| {
                    form::warn(
                        div()
                            .debug_selector(|| String::from("web-unsafe"))
                            .child(prose(words.web_unsafe)),
                    )
                }),
            )
        });
        let rows = [name_row, reach_row]
            .into_iter()
            .chain(self.offers_web().then_some(web_row))
            .chain(address_row);
        form::filled(theme, form::rows(theme, rows))
    }
}
