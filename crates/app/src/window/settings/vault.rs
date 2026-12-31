//! The vault section of the settings, where the owner sees the secrets and site accounts dotori
//! keeps and edits, unlinks or forgets each one.

use gpui::App;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;

use super::Note;
use super::SettingsView;
use super::fields::edit_actions;
use super::fields::field_box;
use super::fields::field_ringed;
use super::fields::masked_field;
use super::fields::save_button;
use super::fields::switch;
use super::fields::text_button;
use crate::accounts;
use crate::accounts::Site;
use crate::accounts::Unchanged;
use crate::secrets;
use crate::secrets::Named;
use crate::site_icons::Source;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folded;
use crate::window::form;
use crate::window::input::TextInput;
use crate::window::pages::finds;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Mark;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::worded::vault::vault_failed;
use crate::words::words;

impl SettingsView {
    pub(super) fn unlink(&mut self, name: &str, cx: &mut Context<Self>) {
        let unlinked =
            accounts::forget(&self.vault, name).map_err(|error| vault_failed(false, &error));
        self.refresh_vault(unlinked, cx);
    }

    fn forget_secret(&mut self, name: &str, cx: &mut Context<Self>) {
        let forgotten =
            secrets::forget(&self.vault, name).map_err(|error| vault_failed(false, &error));
        self.refresh_vault(forgotten, cx);
    }

    fn refresh_vault(&mut self, done: Result<(), String>, cx: &mut Context<Self>) {
        self.kept = self.vault.names().unwrap_or_default();
        self.sites = accounts::sites(&self.vault).unwrap_or_default();
        self.named = secrets::named(&self.vault).unwrap_or_default();
        self.note = done
            .err()
            .map(|error| Note::Failed(SharedString::from(error)));
        cx.notify();
    }

    fn edit_vault(&mut self, edit: VaultEdit, cx: &mut Context<Self>) {
        let form = VaultForm {
            edit,
            note: None,
            bad: None,
        };
        self.vault_form.open_only(form.row(), form, cx);
        self.slides.remove(VAULT_TRUSTED);
        cx.notify();
    }

    fn edit_secret(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(named) = self.named.iter().find(|named| named.name == name) else {
            return;
        };
        let hosts = Self::text_field(
            if named.commands {
                words().settings.optional
            } else {
                "api.example.com"
            },
            Some(named.hosts.join(", ")),
            cx,
        );
        let id = Self::text_field(words().settings.optional, named.id.clone(), cx);
        let value = masked_field(cx);
        let name = named.name.clone();
        self.edit_vault(
            VaultEdit::Secret {
                name,
                hosts,
                id,
                value,
            },
            cx,
        );
    }

    pub(super) fn edit_site(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(site) = self.sites.iter().find(|site| site.name == name) else {
            return;
        };
        let label = Self::text_field("", Some(site.site.clone()), cx);
        let id = Self::text_field(words().settings.no_id, site.id.clone(), cx);
        let password = masked_field(cx);
        let (name, trusted) = (site.name.clone(), site.trusted);
        self.edit_vault(
            VaultEdit::Site {
                name,
                label,
                id,
                password,
                trusted,
            },
            cx,
        );
    }

    fn close_vault_edit(&mut self, cx: &mut Context<Self>) {
        self.vault_form.close_all(cx);
        cx.notify();
    }

    pub(super) fn keeps_value(&self, name: &str, hosts: &[String]) -> bool {
        self.named
            .iter()
            .find(|named| named.name == name)
            .is_some_and(|named| secrets::widens_none(&named.hosts, hosts))
    }

    fn save_vault_edit(&mut self, cx: &mut Context<Self>) {
        let said = &words().settings;
        let Some(form) = self.vault_form.get() else {
            return;
        };
        let read = |input: &Entity<TextInput>| input.read(cx).text().to_owned();
        let refused = match &form.edit {
            VaultEdit::Secret {
                name,
                hosts,
                id,
                value,
            } => {
                let (id, value) = (read(id), read(value));
                match secrets::hosts_of(
                    &typed_hosts(&read(hosts)),
                    secrets::for_commands(&self.vault, name),
                ) {
                    Err(_) => Some((
                        Some(VaultBad::Hosts),
                        SharedString::from(said.vault_hosts_shape),
                    )),
                    Ok(hosts) if value.trim().is_empty() && !self.keeps_value(name, &hosts) => {
                        Some((
                            Some(VaultBad::Value),
                            SharedString::from(said.vault_value_again),
                        ))
                    }
                    Ok(hosts) => secrets::change(&self.vault, name, &value, &hosts, Some(&id))
                        .err()
                        .map(|error| (None, SharedString::from(vault_failed(true, &error)))),
                }
            }
            VaultEdit::Site {
                name,
                label,
                id,
                password,
                trusted,
            } => {
                let (label, id, password) = (read(label), read(id), read(password));
                match accounts::change(&self.vault, name, &label, &id, &password, *trusted) {
                    Ok(()) | Err(Unchanged::Gone) => None,
                    Err(Unchanged::Label) => Some((
                        Some(VaultBad::Label),
                        SharedString::from(if label.trim().is_empty() {
                            String::from(said.vault_needs_name)
                        } else {
                            (said.name_too_long)(accounts::LONGEST_LABEL)
                        }),
                    )),
                    Err(Unchanged::Taken) => Some((
                        Some(VaultBad::Id),
                        SharedString::from((said.vault_id_taken)(id.trim())),
                    )),
                    Err(Unchanged::Vault(error)) => {
                        Some((None, SharedString::from(vault_failed(true, &error))))
                    }
                }
            }
        };
        match refused {
            Some((bad, note)) => {
                if let Some(form) = self.vault_form.get_mut() {
                    form.note = Some(note);
                    form.bad = bad;
                }
                cx.notify();
            }
            None => {
                self.vault_form.close_all(cx);
                self.refresh_vault(Ok(()), cx);
            }
        }
    }

    fn vault_edit_body(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        form: &VaultForm,
    ) -> Div {
        let said = &words().settings;
        let fields = match &form.edit {
            VaultEdit::Secret {
                hosts, id, value, ..
            } => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(field_ringed(
                    theme,
                    window,
                    cx,
                    said.vault_hosts,
                    [],
                    hosts,
                    form.bad == Some(VaultBad::Hosts),
                ))
                .child(field_ringed(
                    theme,
                    window,
                    cx,
                    words().chat.login_name,
                    [],
                    id,
                    false,
                ))
                .child(form::row(
                    theme,
                    said.token,
                    field_box(theme, window, cx, value, form.bad == Some(VaultBad::Value)),
                    [],
                )),
            VaultEdit::Site {
                label,
                id,
                password,
                trusted,
                ..
            } => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(field_ringed(
                    theme,
                    window,
                    cx,
                    said.name,
                    [],
                    label,
                    form.bad == Some(VaultBad::Label),
                ))
                .child(field_ringed(
                    theme,
                    window,
                    cx,
                    words().chat.login_name,
                    [],
                    id,
                    form.bad == Some(VaultBad::Id),
                ))
                .child(form::row(
                    theme,
                    words().chat.login_secret,
                    field_box(theme, window, cx, password, false),
                    [],
                ))
                .child(form::row_beside(
                    theme,
                    said.trusted,
                    switch(theme, VAULT_TRUSTED, *trusted, self.flipped(VAULT_TRUSTED))
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| {
                            if let Some(VaultForm {
                                edit: VaultEdit::Site { trusted, .. },
                                ..
                            }) = view.vault_form.get_mut()
                            {
                                *trusted = !*trusted;
                            }
                            view.slid(VAULT_TRUSTED, 0);
                            cx.notify();
                        })),
                    [],
                )),
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .pt_1()
            .child(fields)
            .children(
                form.note
                    .clone()
                    .map(|note| div().text_xs().text_color(theme.danger).child(note)),
            )
            .child(edit_actions(
                text_button(theme, "vault-edit-cancel", said.connector_cancel)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| view.close_vault_edit(cx))),
                save_button(theme, "vault-save", said.save)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| view.save_vault_edit(cx))),
            ))
    }

    /// Whether the vault's head shows its search: while the vault keeps anything, and while a
    /// query is typed, so a query never hides what is kept after it.
    pub(super) fn searches_vault(&self, cx: &App) -> bool {
        !(self.sites.is_empty() && self.named.is_empty())
            || !self.vault_search.read(cx).text().is_empty()
    }

    /// The secrets and site accounts that every word of the vault's query finds, by a secret's
    /// name, hosts or id and by a site's name, host or id.
    pub(super) fn shown_vault(&self, cx: &App) -> (Vec<&Named>, Vec<&Site>) {
        let query = self.vault_search.read(cx).text().to_owned();
        let named: Vec<&Named> = self
            .named
            .iter()
            .filter(|named| {
                let texts: Vec<&str> = std::iter::once(named.name.as_str())
                    .chain(named.hosts.iter().map(String::as_str))
                    .chain(named.id.as_deref())
                    .collect();
                finds(&query, &texts)
            })
            .collect();
        let sites: Vec<&Site> = self
            .sites
            .iter()
            .filter(|site| {
                let host = accounts::host(&site.origin);
                finds(
                    &query,
                    &[site.site.as_str(), &host, site.id.as_deref().unwrap_or("")],
                )
            })
            .collect();
        (named, sites)
    }

    pub(super) fn vault_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let said = &words().settings;
        if self.sites.is_empty() && self.named.is_empty() {
            return form::empty(theme, said.vault_empty);
        }
        let (named, sites) = self.shown_vault(cx);
        if named.is_empty() && sites.is_empty() {
            return form::empty(theme, said.no_match);
        }
        let columns = [
            Column {
                name: said.vault_site,
                width: Width::Share(0.5),
            },
            Column {
                name: said.vault_account,
                width: Width::Rest,
            },
        ];
        let secrets = named.into_iter().map(|named| {
            let name = named.name.clone();
            let forget = table::remove(
                theme,
                SharedString::from(format!("forget-{name}")),
                &words().removals.secret,
                name.clone(),
                cx,
                {
                    let name = name.clone();
                    move |view: &mut SettingsView, cx| view.forget_secret(&name, cx)
                },
            );
            let key = format!("secret-{name}");
            let form = self.vault_form.find(&key, cx);
            let open = form.as_ref().is_some_and(Folded::opens);
            Row::new(
                key,
                vec![
                    table::named(
                        theme,
                        &Mark::picture_or_letter(None, &name),
                        &name,
                        named.hosts.join(", ").as_str(),
                    ),
                    table::stacked(
                        theme,
                        named.id.as_deref().unwrap_or(said.token),
                        if named.commands {
                            said.token_for_commands
                        } else {
                            said.token_sent
                        },
                    ),
                ],
            )
            .removed_by(forget)
            .opens(cx.listener(move |view, _, _, cx| {
                if open {
                    view.close_vault_edit(cx);
                } else {
                    view.edit_secret(&name, cx);
                }
            }))
            .folds(form, |form| self.vault_edit_body(theme, window, cx, form))
        });
        let mut rows: Vec<Row> = secrets.collect();
        let sites = sites.into_iter().map(|site| {
            let name = site.name.clone();
            let mark = Mark::looked_up(
                self.site_icon(&Source::Site(site.origin.clone())),
                &site.site,
            );
            let id = site.id.as_deref().unwrap_or(said.no_id);
            let login = if site.trusted {
                said.logs_in_alone
            } else {
                said.login_asks
            };
            let unlink = table::remove(
                theme,
                SharedString::from(format!("unlink-{name}")),
                &words().removals.site,
                site.site.clone(),
                cx,
                {
                    let name = name.clone();
                    move |view: &mut SettingsView, cx| view.unlink(&name, cx)
                },
            );
            let form = self.vault_form.find(&name, cx);
            let open = form.as_ref().is_some_and(Folded::opens);
            Row::new(
                name.clone(),
                vec![
                    table::named(
                        theme,
                        &mark,
                        &site.site,
                        accounts::host(&site.origin).as_str(),
                    ),
                    table::stacked(theme, id, login),
                ],
            )
            .removed_by(unlink)
            .opens(cx.listener(move |view, _, _, cx| {
                if open {
                    view.close_vault_edit(cx);
                } else {
                    view.edit_site(&name, cx);
                }
            }))
            .folds(form, |form| self.vault_edit_body(theme, window, cx, form))
        });
        rows.extend(sites);
        table(theme, &columns, rows)
    }
}

pub(super) enum VaultEdit {
    Secret {
        name: String,
        hosts: Entity<TextInput>,
        id: Entity<TextInput>,
        value: Entity<TextInput>,
    },
    Site {
        name: String,
        label: Entity<TextInput>,
        id: Entity<TextInput>,
        password: Entity<TextInput>,
        trusted: bool,
    },
}

pub(super) struct VaultForm {
    pub(super) edit: VaultEdit,
    pub(super) note: Option<SharedString>,
    pub(super) bad: Option<VaultBad>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VaultBad {
    Hosts,
    Value,
    Label,
    Id,
}

impl VaultForm {
    fn row(&self) -> String {
        match &self.edit {
            VaultEdit::Secret { name, .. } => format!("secret-{name}"),
            VaultEdit::Site { name, .. } => name.clone(),
        }
    }
}

pub(super) fn typed_hosts(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|host| !host.is_empty())
        .map(str::to_owned)
        .collect()
}

const VAULT_TRUSTED: &str = "vault-trusted";
