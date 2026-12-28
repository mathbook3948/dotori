use std::sync::Arc;

use dotori_link::window::ToWindow;
use gpui::Context;
use gpui::ImageSource;
use gpui::ObjectFit;
use gpui::RenderImage;
use gpui::div;
use gpui::img;
use gpui::prelude::*;
use gpui::px;

use crate::window::attach::Thumb;
use crate::window::skeleton;
use crate::window::theme::Theme;

use super::super::ChatView;

fn spot_picture(encoded: &str) -> Option<Arc<RenderImage>> {
    let mut part = crate::desktop_spot::unmarked(encoded)?;
    for pixel in part.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(part)])))
}

impl ChatView {
    pub(in crate::window::chat) fn load_spots(&mut self, cx: &mut Context<Self>) {
        let from = self.spots_looked.min(self.lines.len());
        self.spots_looked = self.lines.len();
        let wanted: Vec<(u64, String)> = self.lines[from..]
            .iter()
            .filter_map(|line| match line.itself() {
                ToWindow::Ask {
                    id, tool, input, ..
                } if tool == crate::desktop::ACT_ON_DESKTOP && !self.spots.contains_key(id) => {
                    serde_json::from_str::<serde_json::Value>(input)
                        .ok()?
                        .get(crate::desktop::shown::SPOT)?
                        .as_str()
                        .map(|spot| (*id, spot.to_owned()))
                }
                _ => None,
            })
            .collect();
        for (id, spot) in wanted {
            self.spots.insert(id, Thumb::Loading);
            cx.spawn(async move |view, cx| {
                let picture = cx
                    .background_spawn(async move { spot_picture(&spot) })
                    .await;
                let _ = view.update(cx, |view, cx| {
                    view.spots
                        .insert(id, picture.map_or(Thumb::Unreadable, Thumb::Ready));
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(super) fn spot_view(&self, theme: &Theme, id: u64) -> Option<gpui::AnyElement> {
        let (width, height) = crate::desktop_spot::SHOWN;
        match self.spots.get(&id)? {
            Thumb::Ready(picture) => {
                let size = picture.size(0);
                Some(
                    img(ImageSource::Render(Arc::clone(picture)))
                        .debug_selector(move || format!("spot-{id}"))
                        .w(px(size.width.0 as f32))
                        .h(px(size.height.0 as f32))
                        .max_w_full()
                        .object_fit(ObjectFit::Contain)
                        .rounded_lg()
                        .into_any_element(),
                )
            }
            Thumb::Loading => Some(
                skeleton::breathing(
                    ("spot-loading", id),
                    div()
                        .w(px(width as f32))
                        .h(px(height as f32))
                        .max_w_full()
                        .rounded_lg()
                        .bg(theme.selection),
                )
                .into_any_element(),
            ),
            Thumb::Unreadable => None,
        }
    }
}
