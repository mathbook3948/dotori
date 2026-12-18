//! What the graph shows at the moment: lines, dots and names placed for the camera, and how
//! they are painted.

use dotori_memory::Naming;
use gpui::App;
use gpui::BorderStyle;
use gpui::Bounds;
use gpui::Corners;
use gpui::FontWeight;
use gpui::Hsla;
use gpui::PathBuilder;
use gpui::Pixels;
use gpui::Point;
use gpui::Rgba;
use gpui::SharedString;
use gpui::TextRun;
use gpui::TransformationMatrix;
use gpui::Window;
use gpui::point;
use gpui::px;
use gpui::quad;
use gpui::size;

use crate::window::map_layout::FAR_NAME;
use crate::window::map_layout::NAME;
use crate::window::map_layout::NAME_GAP;
use crate::window::map_layout::Side;
use crate::window::map_layout::name_zoom;
use crate::window::parts::typeface;
use crate::window::theme::Theme;
use crate::words::words;

use super::MapView;
use super::Node;

const FACT_LABEL_CHARS: usize = 16;
const READ_FACTS_FROM: f32 = 1.6;
const DIMMED: f32 = 0.3;
const FAR_FADE: f32 = 0.45;
const ICON_SHARE: f32 = 1.1;
const SMALLEST_ICON_RADIUS: f32 = 9.;

#[derive(Default)]
pub(super) struct Scene {
    lines: Vec<Line>,
    pub(super) dots: Vec<Dot>,
    pub(super) labels: Vec<Label>,
}

struct Line {
    from: Point<Pixels>,
    to: Point<Pixels>,
    color: Hsla,
    dashed: bool,
    bold: bool,
}

pub(super) struct Dot {
    at: Point<Pixels>,
    radius: f32,
    fill: Hsla,
    ring: Option<Hsla>,
    pub(super) icon: Option<(&'static str, Hsla)>,
}

#[derive(Clone, Copy)]
enum Placing {
    Inside,
    Above,
    Below,
    Left,
    Right,
}

pub(super) struct Label {
    pub(super) text: SharedString,
    pub(super) at: Point<Pixels>,
    place: Placing,
    color: Hsla,
    size: f32,
    bold: bool,
}

pub(super) fn paint(scene: Scene, window: &mut Window, cx: &mut App) {
    let mut strokes: Vec<((bool, bool, Hsla), PathBuilder)> = Vec::new();
    for line in &scene.lines {
        let style = (line.dashed, line.bold, line.color);
        let at = match strokes.iter().position(|(known, _)| *known == style) {
            Some(at) => at,
            None => {
                let width = if line.bold { px(2.) } else { px(1.25) };
                let mut builder = PathBuilder::stroke(width);
                if line.dashed {
                    builder = builder.dash_array(&[px(4.), px(4.)]);
                }
                strokes.push((style, builder));
                strokes.len() - 1
            }
        };
        let builder = &mut strokes[at].1;
        builder.move_to(line.from);
        builder.line_to(line.to);
    }
    for ((_, _, color), builder) in strokes {
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    }
    for dot in &scene.dots {
        let radius = px(dot.radius);
        let bounds = Bounds::new(
            point(dot.at.x - radius, dot.at.y - radius),
            size(radius * 2., radius * 2.),
        );
        window.paint_quad(quad(
            bounds,
            Corners::all(radius),
            dot.fill,
            if dot.ring.is_some() { px(1.5) } else { px(0.) },
            dot.ring.unwrap_or_default(),
            BorderStyle::Solid,
        ));
        if let Some((icon, color)) = dot.icon {
            let half = radius * ICON_SHARE / 2.;
            let bounds = Bounds::new(
                point(dot.at.x - half, dot.at.y - half),
                size(half * 2., half * 2.),
            );
            let _ = window.paint_svg(
                bounds,
                SharedString::new_static(icon),
                TransformationMatrix::unit(),
                color,
                cx,
            );
        }
    }
    for label in &scene.labels {
        let mut font = typeface();
        if label.bold {
            font.weight = FontWeight::SEMIBOLD;
        }
        let size = px(label.size);
        let line = window.text_system().shape_line(
            label.text.clone(),
            size,
            &[TextRun {
                len: label.text.len(),
                font,
                color: label.color,
                background_color: None,
                underline: None,
                strikethrough: None,
            }],
            None,
        );
        let height = size * 1.3;
        let origin = match label.place {
            Placing::Inside => point(label.at.x - line.width / 2., label.at.y - height / 2.),
            Placing::Below => point(label.at.x - line.width / 2., label.at.y),
            Placing::Right => point(label.at.x, label.at.y - height / 2.),
            Placing::Left => point(label.at.x - line.width, label.at.y - height / 2.),
            Placing::Above => point(label.at.x - line.width / 2., label.at.y - height),
        };
        let _ = line.paint(origin, height, window, cx);
    }
}

fn clipped(text: &SharedString) -> SharedString {
    if text.chars().count() <= FACT_LABEL_CHARS {
        return text.clone();
    }
    let mut cut: String = text.chars().take(FACT_LABEL_CHARS - 1).collect();
    cut.push('…');
    SharedString::from(cut)
}

impl MapView {
    pub(super) fn scene(&self, theme: &Theme) -> Scene {
        let near = self.near_chosen();
        let lit = |node: usize| near.as_ref().is_none_or(|near| near[node]);
        let fade = |color: Rgba, node: usize| -> Hsla {
            let color: Hsla = color.into();
            let color = if near.is_none() && self.layout.is_far(node) {
                color.opacity(FAR_FADE)
            } else {
                color
            };
            if lit(node) {
                color
            } else {
                color.opacity(DIMMED)
            }
        };
        let read_all = self.camera.scale >= READ_FACTS_FROM;
        let named_near = self.chosen_fact().is_some();
        let unit = self.unit();
        let mut scene = Scene::default();
        let pointed = |n: usize| self.hovered == Some(n);
        for &(a, b) in &self.ties {
            if !self.layout.shows_line(a, b) && !pointed(a) && !pointed(b) {
                continue;
            }
            let color: Hsla = theme.line.into();
            let color = if near.is_some() {
                color.opacity(DIMMED)
            } else if self.layout.is_far(a) || self.layout.is_far(b) {
                color.opacity(FAR_FADE)
            } else {
                color
            };
            scene.lines.push(Line {
                from: self.place(self.layout.at(a)),
                to: self.place(self.layout.at(b)),
                color,
                dashed: false,
                bold: false,
            });
        }
        let homes = self.homes();
        for edge in &self.edges {
            let on_chosen = Some(edge.fact) == self.chosen;
            let home = homes[edge.fact] == Some(edge.to);
            if !home && !on_chosen && !pointed(edge.fact) && !pointed(edge.to) {
                continue;
            }
            let ink = if on_chosen { theme.primary } else { theme.line };
            let color = if lit(edge.fact) && lit(edge.to) {
                ink.into()
            } else {
                Hsla::from(ink).opacity(DIMMED)
            };
            scene.lines.push(Line {
                from: self.place(self.layout.at(edge.fact)),
                to: self.place(self.layout.at(edge.to)),
                color,
                dashed: edge.naming == Naming::Mentions,
                bold: on_chosen,
            });
        }
        for (n, node) in self.nodes.iter().enumerate() {
            let at = self.place(self.layout.at(n));
            let radius = self.layout.drawn_radius(n, self.camera.scale) * unit;
            match node {
                Node::Owner | Node::Pcs => {
                    scene.dots.push(Dot {
                        at,
                        radius,
                        fill: fade(theme.surface, n),
                        ring: Some(fade(theme.muted, n)),
                        icon: None,
                    });
                    let said = &words().memory;
                    scene.labels.push(Label {
                        text: SharedString::new_static(if matches!(node, Node::Owner) {
                            said.me
                        } else {
                            said.pcs
                        }),
                        at,
                        place: Placing::Inside,
                        color: fade(theme.text, n),
                        size: NAME * name_zoom(self.camera.scale),
                        bold: true,
                    });
                }
                Node::Group { name, .. } | Node::Entity { name, .. } => {
                    scene.dots.push(match node {
                        Node::Entity { kind, pc, .. } => Dot {
                            at,
                            radius,
                            fill: fade(kind.ink(theme), n),
                            ring: None,
                            icon: (radius >= SMALLEST_ICON_RADIUS)
                                .then(|| (kind.icon(*pc), fade(theme.on(kind.ink(theme)), n))),
                        },
                        _ => Dot {
                            at,
                            radius,
                            fill: fade(theme.surface, n),
                            ring: Some(fade(theme.muted, n)),
                            icon: None,
                        },
                    });
                    let far = self.layout.is_far(n);
                    let gap = px(radius + NAME_GAP * unit);
                    let (at, place) = match self.layout.side(n) {
                        Side::Right => (point(at.x + gap, at.y), Placing::Right),
                        Side::Left => (point(at.x - gap, at.y), Placing::Left),
                        Side::Above => (point(at.x, at.y - gap), Placing::Above),
                        Side::Below => (point(at.x, at.y + gap), Placing::Below),
                    };
                    scene.labels.push(Label {
                        text: name.clone(),
                        at,
                        place,
                        color: fade(theme.text, n),
                        size: NAME * name_zoom(self.camera.scale) * if far { FAR_NAME } else { 1. },
                        bold: !far,
                    });
                }
                Node::Fact { id, text } => {
                    let chosen = Some(n) == self.chosen;
                    let found = self.found.as_ref().is_some_and(|found| found.contains(id));
                    let ink = if chosen || found {
                        theme.primary
                    } else {
                        theme.muted
                    };
                    scene.dots.push(Dot {
                        at,
                        radius: if chosen { radius * 1.5 } else { radius },
                        fill: fade(ink, n),
                        ring: None,
                        icon: None,
                    });
                    let shows = !chosen
                        && (read_all
                            || (found && near.is_none())
                            || Some(n) == self.hovered
                            || (named_near && near.as_ref().is_some_and(|near| near[n])));
                    if shows {
                        scene.labels.push(Label {
                            text: clipped(text),
                            at: point(at.x + px(radius) + px(6.), at.y),
                            place: Placing::Right,
                            color: fade(if found { theme.text } else { theme.muted }, n),
                            size: 12. * self.camera.scale.clamp(0.9, 1.3),
                            bold: false,
                        });
                    }
                }
            }
        }
        scene
    }
}
