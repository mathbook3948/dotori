//! The files the owner sends from the chat window: picking or pasting them into the composer,
//! taking one off, and the chips and thumbnails shown for them on a sent message.

use std::path::Path;
use std::path::PathBuf;

use dotori_link::window::ToWindow;
use gpui::ClickEvent;
use gpui::Context;
use gpui::ElementId;
use gpui::Image;
use gpui::SharedString;
use gpui::Window;
use gpui::prelude::*;

use super::ChatView;
use crate::home::Home;
use crate::window::attach;
use crate::window::focus::TabStopExt;
use crate::window::hug::Edge;
use crate::window::pick;
use crate::window::pick::Ask;
use crate::window::picture::Closed;
use crate::window::picture::PictureView;
use crate::window::spaced;
use crate::window::spaced::Spaced;
use crate::window::theme::Theme;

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
        let unseen = self.unseen_files(&self.lines[from..]);
        self.look_for(unseen, cx);
    }

    pub(super) fn look_at_files(&mut self, lines: &[ToWindow], cx: &mut Context<Self>) {
        let unseen = self.unseen_files(lines);
        self.look_for(unseen, cx);
    }

    fn unseen_files(&self, lines: &[ToWindow]) -> Vec<PathBuf> {
        lines
            .iter()
            .filter_map(|line| match line.itself() {
                ToWindow::Owner { files, .. }
                | ToWindow::Reply { files, .. }
                | ToWindow::Traffic { files, .. } => Some(files),
                _ => None,
            })
            .flatten()
            .map(PathBuf::from)
            .filter(|path| !self.sent_files.contains_key(path))
            .collect()
    }

    fn look_for(&mut self, unseen: Vec<PathBuf>, cx: &mut Context<Self>) {
        if unseen.is_empty() {
            return;
        }
        for path in &unseen {
            self.sent_files.insert(path.clone(), true);
        }
        cx.spawn(async move |view, cx| {
            let there = cx
                .background_spawn(async move {
                    unseen
                        .into_iter()
                        .map(|path| {
                            let there = path.is_file();
                            (path, there)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.sent_files.extend(there);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn load_thumbs(&mut self, cx: &mut Context<Self>) {
        let wanted: Vec<PathBuf> = self
            .drafts
            .iter()
            .chain(
                self.sent_files
                    .iter()
                    .filter(|(_, there)| **there)
                    .map(|(path, _)| path),
            )
            .filter(|path| attach::is_picture(path) && !self.thumbs.contains_key(*path))
            .cloned()
            .collect();
        for path in wanted {
            self.thumbs.insert(path.clone(), attach::Thumb::Loading);
            cx.spawn(async move |view, cx| {
                let read = path.clone();
                let thumb = cx
                    .background_spawn(async move { attach::thumbnail(&read) })
                    .await;
                let _ = view.update(cx, |view, cx| {
                    view.thumbs.insert(
                        path,
                        thumb.map_or(attach::Thumb::Unreadable, attach::Thumb::Ready),
                    );
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(super) fn shown(&self, path: &Path) -> attach::Shown {
        if attach::is_picture(path) {
            attach::Thumb::shown(self.thumbs.get(path))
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
            .filter(|path| matches!(self.shown(path), attach::Shown::Picture(_)))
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

    pub(super) fn sent_chips(
        &self,
        theme: &Theme,
        n: usize,
        files: &[String],
        edge: Edge,
        cx: &mut Context<Self>,
    ) -> Spaced {
        spaced::wrapping()
            .when(edge == Edge::End, Styled::justify_end)
            .gap_2()
            .children(files.iter().enumerate().map(|(at, file)| {
                let path = PathBuf::from(file);
                let there = self.sent_files.get(&path).copied().unwrap_or(true);
                let shown = if there {
                    self.shown(&path)
                } else {
                    attach::Shown::Gone
                };
                let picture = matches!(shown, attach::Shown::Picture(_));
                let beside: Vec<PathBuf> = if picture {
                    files.iter().map(PathBuf::from).collect()
                } else {
                    Vec::new()
                };
                attach::chip(
                    ElementId::from(SharedString::from(format!("sent-{n}-{at}"))),
                    &path,
                    shown,
                    theme,
                    None,
                )
                .when(there, |chip| {
                    chip.cursor_pointer()
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                            if picture {
                                view.look_at(
                                    &path,
                                    beside.iter().map(PathBuf::as_path),
                                    window,
                                    cx,
                                );
                            } else {
                                cx.open_with_system(&path);
                            }
                        }))
                })
            }))
    }
}
