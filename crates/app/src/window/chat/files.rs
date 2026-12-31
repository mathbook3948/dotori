//! The files the owner sends from the chat window: picking or pasting them into the composer,
//! taking one off, and the chips and thumbnails shown for them on a sent message.

use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;

use dotori_link::window::FromWindow;
use dotori_link::window::ToWindow;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::ElementId;
use gpui::Image;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;

use super::ChatView;
use crate::home::Home;
use crate::window::attach;
use crate::window::attach::Size;
use crate::window::focus::TabStopExt;
use crate::window::hug::Edge;
use crate::window::pick;
use crate::window::pick::Ask;
use crate::window::picture::Closed;
use crate::window::picture::PictureView;
use crate::window::spaced;
use crate::window::spaced::Spaced;
use crate::window::theme::Theme;

/// Where a file on a sent message is, as far as this window knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Held {
    /// On this PC, at this path.
    Here(PathBuf),
    /// Not at its place on this PC, and the daemon looks for it.
    Sought,
    /// The owner asked for it, and it is on its way from another PC.
    Coming,
    /// On another PC.
    Elsewhere,
    Gone,
}

fn files_in(lines: &[ToWindow]) -> Vec<(PathBuf, Size)> {
    lines
        .iter()
        .filter_map(|line| match line.itself() {
            ToWindow::Reply { files, .. } => Some((files, Size::among(files))),
            ToWindow::Owner { files, .. } | ToWindow::Traffic { files, .. } => {
                Some((files, Size::Small))
            }
            _ => None,
        })
        .flat_map(|(files, size)| files.iter().map(move |file| (PathBuf::from(file), size)))
        .collect()
}

impl ChatView {
    pub(super) fn attach(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        cx.spawn(async move |view, cx| {
            let paths = cx
                .background_spawn(async move { attach::sendable(paths) })
                .await;
            let _ = view.update(cx, |view, cx| {
                for path in paths {
                    if !view.drafts.contains(&path) {
                        view.drafts.push(path);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn choose_files(&mut self, window: &Window, cx: &mut Context<Self>) {
        let chosen = pick::files(
            Ask {
                title: None,
                near: None,
                many: true,
            },
            Some(window),
        );
        cx.spawn(async move |view, cx| {
            let paths = chosen.await;
            if !paths.is_empty() {
                let _ = view.update(cx, |view, cx| view.attach(paths, cx));
            }
        })
        .detach();
    }

    pub(super) fn keep_pasted(&mut self, picture: Image, cx: &mut Context<Self>) {
        let Some(work) = self.home.as_ref().map(Home::work) else {
            return;
        };
        cx.spawn(async move |view, cx| {
            let kept = cx
                .background_spawn(async move {
                    dotori_mcp::downloads::pasted(
                        &work,
                        attach::extension(picture.format()),
                        picture.bytes(),
                    )
                })
                .await;
            if let Ok(path) = kept {
                let _ = view.update(cx, |view, cx| view.attach(vec![path], cx));
            }
        })
        .detach();
    }

    pub(super) fn take_off(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.drafts.retain(|draft| draft != path);
        cx.notify();
    }

    pub(super) fn look_at_sent(&mut self, cx: &mut Context<Self>) {
        let from = self.looked_at.min(self.lines.len());
        self.looked_at = self.lines.len();
        let named = files_in(&self.lines[from..]);
        self.look_for(named, cx);
    }

    pub(super) fn look_at_files(&mut self, lines: &[ToWindow], cx: &mut Context<Self>) {
        self.look_for(files_in(lines), cx);
    }

    fn look_for(&mut self, named: Vec<(PathBuf, Size)>, cx: &mut Context<Self>) {
        let mut paths = HashSet::new();
        for (path, size) in named {
            let held = self
                .sent_files
                .entry(path.clone())
                .or_insert_with(|| Held::Here(path.clone()));
            if !matches!(held, Held::Sought | Held::Coming) {
                paths.insert(path.clone());
            }
            self.sent_sizes.insert((path, size));
        }
        if paths.is_empty() {
            return;
        }
        cx.spawn(async move |view, cx| {
            let looked = cx
                .background_spawn(async move {
                    paths
                        .into_iter()
                        .map(|path| {
                            let stamp = attach::stamp(&path);
                            (path, stamp)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                for (path, stamp) in looked {
                    match stamp {
                        Some(stamp) => {
                            view.stamped(path.clone(), stamp);
                            view.sent_files.insert(path.clone(), Held::Here(path));
                        }
                        None => view.seek(path, false),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn stamped(&mut self, path: PathBuf, stamp: attach::Stamp) {
        if self
            .stamps
            .insert(path.clone(), stamp)
            .is_some_and(|before| before != stamp)
        {
            self.thumbs.retain(|(of, _), _| *of != path);
        }
    }

    fn seek(&mut self, path: PathBuf, whole: bool) {
        let asked = self.say.send(FromWindow::SeekFile {
            path: path.to_string_lossy().into_owned(),
            whole,
        });
        let held = match (asked, whole) {
            (Err(_), _) => Held::Gone,
            (Ok(()), true) => Held::Coming,
            (Ok(()), false) => match self.sent_files.get(&path) {
                Some(Held::Here(copy)) if *copy != path => return,
                _ => Held::Sought,
            },
        };
        self.sent_files.insert(path, held);
    }

    pub(super) fn sought(
        &mut self,
        path: String,
        at: Option<String>,
        elsewhere: bool,
        cx: &mut Context<Self>,
    ) {
        let path = PathBuf::from(path);
        let at = at.map(PathBuf::from);
        let held = match &at {
            Some(at) => Held::Here(at.clone()),
            None if elsewhere => Held::Elsewhere,
            None => Held::Gone,
        };
        let asked = self.sent_files.insert(path.clone(), held.clone());
        if let (Some(Held::Coming), Held::Here(at)) = (asked, held)
            && !attach::is_picture(&at)
        {
            cx.open_with_system(&at);
        }
        if let Some(at) = at {
            cx.spawn(async move |view, cx| {
                let read = at.clone();
                let stamp = cx
                    .background_spawn(async move { attach::stamp(&read) })
                    .await;
                let _ = view.update(cx, |view, cx| {
                    match stamp {
                        Some(stamp) => view.stamped(at, stamp),
                        None => {
                            view.sent_files.insert(path, Held::Gone);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub(super) fn load_thumbs(&mut self, cx: &mut Context<Self>) {
        let sent = self.sent_sizes.iter().filter_map(|(path, size)| {
            let Some(Held::Here(at)) = self.sent_files.get(path) else {
                return None;
            };
            self.stamps.contains_key(at).then_some((at, *size))
        });
        let wanted: Vec<(PathBuf, Size)> = self
            .drafts
            .iter()
            .map(|path| (path, Size::Small))
            .chain(sent)
            .filter(|(path, _)| attach::is_picture(path))
            .map(|(path, size)| (path.clone(), size))
            .filter(|picture| !self.thumbs.contains_key(picture))
            .collect();
        for (path, size) in wanted {
            let stamp = self.stamps.get(&path).copied();
            self.thumbs
                .insert((path.clone(), size), attach::Thumb::Loading);
            cx.spawn(async move |view, cx| {
                let read = path.clone();
                let thumb = cx
                    .background_spawn(async move { attach::thumbnail(&read, size) })
                    .await;
                let _ = view.update(cx, |view, cx| {
                    let now = view.stamps.get(&path).copied();
                    if stamp.is_none() || stamp == now {
                        view.thumbs.insert(
                            (path, size),
                            thumb.map_or(attach::Thumb::Unreadable, attach::Thumb::Ready),
                        );
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    pub(super) fn shown(&self, path: &Path, size: Size) -> attach::Shown {
        if attach::is_picture(path) {
            attach::Thumb::shown(self.thumbs.get(&(path.to_path_buf(), size)))
        } else {
            attach::Shown::File
        }
    }

    /// Shows `picture` large over the window, with the pictures among `beside` to go to from
    /// it: the files it waits in the composer with, or the ones it was sent with.
    pub(super) fn look_at<'a>(
        &mut self,
        picture: &Path,
        beside: impl IntoIterator<Item = &'a Path>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let pictures: Vec<PathBuf> = beside
            .into_iter()
            .filter(|path| {
                [Size::Small, Size::Large, Size::Tile]
                    .into_iter()
                    .all(|size| matches!(self.shown(path, size), attach::Shown::Picture(_)))
            })
            .map(Path::to_path_buf)
            .collect();
        let Some(at) = pictures.iter().position(|path| path == picture) else {
            return;
        };
        let view = cx.new(|cx| PictureView::new(pictures, at, cx));
        cx.subscribe_in(&view, window, |chat, view, _: &Closed, window, cx| {
            view.update(cx, |view, _| view.forget(window));
            chat.looking = None;
            chat.focus_composer = true;
            cx.notify();
        })
        .detach();
        self.looking = Some(view);
        self.menu = None;
        cx.notify();
    }

    /// The files the assistant sent together: the pictures in even rows, and the others in rows
    /// of their own under them.
    pub(super) fn sent_together(
        &self,
        theme: &Theme,
        n: usize,
        files: &[String],
        cx: &mut Context<Self>,
    ) -> Div {
        let size = Size::among(files);
        let (pictures, others): (Vec<_>, Vec<_>) = files
            .iter()
            .enumerate()
            .partition(|(_, file)| attach::is_picture(Path::new(file)));
        div().flex().flex_col().gap_2().max_w_full().children(
            [pictures, others]
                .into_iter()
                .filter(|row| !row.is_empty())
                .map(|row| {
                    self.chips(theme, n, (files, row), size, Edge::Start, cx)
                        .max_w_full()
                }),
        )
    }

    pub(super) fn sent_chips(
        &self,
        theme: &Theme,
        n: usize,
        files: &[String],
        edge: Edge,
        cx: &mut Context<Self>,
    ) -> Spaced {
        let row = files.iter().enumerate().collect();
        self.chips(theme, n, (files, row), Size::Small, edge, cx)
    }

    fn chips(
        &self,
        theme: &Theme,
        n: usize,
        (files, row): (&[String], Vec<(usize, &String)>),
        size: Size,
        edge: Edge,
        cx: &mut Context<Self>,
    ) -> Spaced {
        spaced::wrapping()
            .when(edge == Edge::End, Styled::justify_end)
            .gap_2()
            .children(row.into_iter().map(|(at, file)| {
                let path = PathBuf::from(file);
                let held = self.sent_files.get(&path);
                let here = match held {
                    Some(Held::Here(here)) => Some(here.clone()),
                    None => Some(path.clone()),
                    Some(_) => None,
                };
                let shown = match (&here, held) {
                    (Some(here), _) => self.shown(here, size),
                    (None, Some(Held::Sought | Held::Coming)) if attach::is_picture(&path) => {
                        attach::Shown::Picture(None)
                    }
                    (None, Some(Held::Coming)) => attach::Shown::Coming,
                    (None, Some(Held::Gone)) => attach::Shown::Gone,
                    (None, _) => attach::Shown::File,
                };
                let picture = here.is_some() && matches!(shown, attach::Shown::Picture(_));
                let beside: Vec<PathBuf> = if picture {
                    files
                        .iter()
                        .filter_map(|file| match self.sent_files.get(Path::new(file)) {
                            Some(Held::Here(here)) => Some(here.clone()),
                            _ => None,
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                attach::chip(
                    ElementId::from(SharedString::from(format!("sent-{n}-{at}"))),
                    &path,
                    shown,
                    size,
                    theme,
                    None,
                )
                .when(!matches!(held, Some(Held::Sought | Held::Coming)), |chip| {
                    chip.cursor_pointer()
                        .in_tab_order(theme)
                        .on_click(cx.listener(
                            move |view, _: &ClickEvent, window, cx| match &here {
                                Some(here) if picture => view.look_at(
                                    here,
                                    beside.iter().map(PathBuf::as_path),
                                    window,
                                    cx,
                                ),
                                Some(here) => cx.open_with_system(here),
                                None => {
                                    view.seek(path.clone(), true);
                                    cx.notify();
                                }
                            },
                        ))
                })
            }))
    }
}
