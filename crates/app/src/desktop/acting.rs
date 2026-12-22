//! Acting on a window: binding the model's input to a window and element, asking the owner on
//! a card unless the window or app is allowed, and doing the act.

use std::time::Duration;
use std::time::Instant;

use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolOutput;
use dotori_desktop::Action;
use dotori_desktop::Answer;
use dotori_desktop::Budget;
use dotori_desktop::Failure;
use dotori_desktop::Request;
use dotori_desktop::Shot;
use dotori_desktop::Spot;
use serde_json::Value;
use serde_json::json;

use crate::desktop_apps;
use crate::desktop_apps::Leave;
use crate::words::words;

use super::ALLOW_APP;
use super::ActInput;
use super::Aim;
use super::Allowance;
use super::BOUND;
use super::Bound;
use super::DATA;
use super::Declared;
use super::Desktops;
use super::Doing;
use super::Effect;
use super::OFFERS_APP;
use super::Place;
use super::UNCHANGED;
use super::called;
use super::key_name;
use super::shown;

const ALLOWED_FOR: Duration = Duration::from_secs(30 * 60);

fn allowance(bound: &Bound) -> Allowance {
    (
        bound.at.clone(),
        bound.window.program.clone(),
        bound.window.id.clone(),
    )
}

impl Desktops {
    /// Binds an `act_on_desktop` call to the element its number names in the latest reading of
    /// that window.
    pub(crate) fn bind(&self, input: &str) -> Result<Bound, String> {
        let input: ActInput = serde_json::from_str(input).map_err(|error| error.to_string())?;
        let declared = match input.effect {
            Declared::None => None,
            Declared::Send => Some(Effect::Send),
            Declared::Run => Some(Effect::Run),
            Declared::Delete => Some(Effect::Delete),
            Declared::Pay => Some(Effect::Pay),
        };
        if input.key.is_some() && !matches!(input.action, Doing::PressKey) {
            return Err(String::from("`key` goes only with press_key"));
        }
        let action = match (input.action, input.text) {
            (Doing::Press, None) => Action::Press,
            (Doing::DoubleClick, None) => Action::DoubleClick,
            (Doing::Focus, None) => Action::Focus,
            (Doing::PressKey, None) => Action::PressKey(
                input
                    .key
                    .ok_or_else(|| String::from("`key` is required to press a key"))?,
            ),
            (Doing::SetText, Some(text)) => Action::SetText(text),
            (Doing::SetText, None) => return Err(String::from("`text` is required to set text")),
            (_, Some(_)) => return Err(String::from("`text` goes only with set_text")),
        };
        let at = self.place(input.pc.as_deref())?.at();
        match (input.element, input.x, input.y) {
            (None, Some(x), Some(y)) => {
                return self.bind_spot(at, &input.window, (x, y), action, declared);
            }
            (Some(_), None, None) => {}
            (Some(_), _, _) => {
                return Err(String::from(
                    "give either `element` or `x` and `y`, never both",
                ));
            }
            _ => {
                return Err(String::from(
                    "`element` is required, or `x` and `y` to click a point in the window's \
                     latest picture",
                ));
            }
        }
        let element = input.element.unwrap_or_default();
        let readings = self.readings.lock().expect("unpoisoned");
        let reading = readings
            .iter()
            .find(|reading| reading.at == at && reading.window.id == input.window)
            .ok_or_else(|| {
                String::from(
                    "read this window with read_desktop first; act_on_desktop takes the numbers of \
                     the latest reading",
                )
            })?;
        let target = usize::try_from(element)
            .ok()
            .and_then(|element| element.checked_sub(1))
            .and_then(|index| reading.refs.get(index))
            .ok_or_else(|| format!("the latest reading of this window has no [{element}]"))?;
        let called = called(target.role, &target.label, input.name.as_deref())?;
        Ok(Bound {
            at,
            window: reading.window.clone(),
            aim: Aim::Element(target.clone()),
            action,
            called,
            declared,
            leave: reading.leave,
        })
    }

    fn bind_spot(
        &self,
        at: Option<String>,
        window: &str,
        (x, y): (u32, u32),
        action: Action,
        declared: Option<Effect>,
    ) -> Result<Bound, String> {
        if !matches!(action, Action::Press | Action::DoubleClick) {
            return Err(String::from(
                "a point in a picture takes only press or double_click",
            ));
        }
        let pictures = self.pictures.lock().expect("unpoisoned");
        let pictured = pictures
            .iter()
            .find(|pictured| pictured.at == at && pictured.window.id == window)
            .ok_or_else(|| {
                String::from(
                    "take a picture of this window with screenshot_desktop first; `x` and `y` are \
                     a point in its latest picture, taken after the last act on the window",
                )
            })?;
        let picture = &pictured.picture;
        if x >= picture.width || y >= picture.height {
            return Err(format!(
                "({x}, {y}) is outside the window's latest picture, which is {} by {} pixels",
                picture.width, picture.height
            ));
        }
        Ok(Bound {
            at,
            window: pictured.window.clone(),
            aim: Aim::Spot(Spot {
                frame: picture.frame,
                width: picture.width,
                height: picture.height,
                x,
                y,
            }),
            action,
            called: String::new(),
            declared,
            leave: None,
        })
    }

    /// Whether `bound` waits for the owner: the first act on a window of an app the owner has
    /// not let dotori act on, an act once the owner's OK for the window lapsed, every press
    /// that cannot be taken back or whose control has no words, but for a send in an app where
    /// the owner lets sends go, and the same act again right after it changed nothing in the
    /// window.
    pub(crate) fn asks(&self, bound: &Bound) -> bool {
        let leave = self.leave_now(bound);
        let allowed = leave.is_some() || self.window_allowed(bound);
        !allowed || bound.waits(leave) || self.repeats(bound)
    }

    pub(super) fn window_allowed(&self, bound: &Bound) -> bool {
        self.allowed
            .lock()
            .expect("unpoisoned")
            .get(&allowance(bound))
            .is_some_and(|since| since.elapsed() < ALLOWED_FOR)
    }

    fn leave_now(&self, bound: &Bound) -> Option<Leave> {
        match bound.at {
            None => desktop_apps::leave_of(&self.settings, &bound.window.program),
            Some(_) => bound.leave,
        }
    }

    fn repeats(&self, bound: &Bound) -> bool {
        self.unchanged.lock().expect("unpoisoned").as_ref() == Some(bound)
    }

    pub(super) fn allow(&self, bound: &Bound) {
        self.allowed
            .lock()
            .expect("unpoisoned")
            .insert(allowance(bound), Instant::now());
    }

    /// Lets every window the owner allowed lapse, as when this PC hands the main session on.
    pub(crate) fn forget_allowed(&self) {
        self.allowed.lock().expect("unpoisoned").clear();
    }

    pub(super) async fn act(
        &self,
        bound: &Bound,
        allows: bool,
        heeds: bool,
    ) -> Result<ToolOutput, String> {
        let _hand = self.hand.lock().await;
        if self.cards.get().is_some_and(|cards| cards()) {
            return Err(String::from(
                "a card waits for the owner's answer, and no window is acted on while one waits, \
                 so nothing was done; ask for this again once the owner answered",
            ));
        }
        if heeds && self.heed.spoke_since() {
            return Err(String::from(
                "the owner said something new after you asked for this, so it was not done; \
                 read what the owner said first",
            ));
        }
        if heeds && self.repeats(bound) {
            return Err(String::from(
                "this same act just changed nothing in the window, so it was not done again; \
                 read the window to see why, and ask for it once more only if it should be",
            ));
        }
        let needs = (heeds && (bound.held_back() || !self.window_allowed(bound))).then(|| Leave {
            sends: bound.held_back(),
        });
        let output = self.act_now(bound, allows, needs).await;
        *self.unchanged.lock().expect("unpoisoned") = match &output {
            Ok((_, true)) => Some(bound.clone()),
            _ => None,
        };
        output.map(|(output, _)| output)
    }

    async fn act_now(
        &self,
        bound: &Bound,
        allows: bool,
        needs: Option<Leave>,
    ) -> Result<(ToolOutput, bool), String> {
        let place = self.place_at(bound.at.as_deref())?;
        let (window, program) = (bound.window.id.clone(), bound.window.program.clone());
        let request = match &bound.aim {
            Aim::Element(target) => Request::Act {
                window,
                program,
                target: target.clone(),
                action: bound.action.clone(),
                budget: Budget::MOST,
            },
            Aim::Spot(spot) => Request::Click {
                window,
                program,
                spot: *spot,
                around: self.around(bound, spot).ok_or_else(|| {
                    String::from(
                        "the window's picture this click aims in is no longer kept, so nothing \
                         was clicked; take a new picture and aim in it",
                    )
                })?,
                times: if bound.action == Action::DoubleClick {
                    2
                } else {
                    1
                },
                budget: Budget::MOST,
            },
        };
        let (pc, answer, leave) = self.ask(place, request, needs).await?;
        if matches!(
            answer,
            Answer::Acted { .. } | Answer::Failed(Failure::Unanswered | Failure::Other(_))
        ) {
            self.unlooked(bound.at.as_deref(), &bound.window.id);
        }
        match answer {
            Answer::Acted { window, summary } => {
                if allows {
                    self.allow(bound);
                }
                let unchanged = self.saw(bound.at.clone(), &window, &summary, leave);
                let done = match (&bound.aim, &bound.action) {
                    (Aim::Spot(_), Action::Press) => "Clicked",
                    (_, Action::Press) => "Pressed",
                    (_, Action::DoubleClick) => "Double-clicked",
                    (_, Action::SetText(_)) => "Set the text of",
                    (_, Action::Focus) => "Moved the keyboard to",
                    (_, Action::PressKey(_)) => "Pressed a key in",
                };
                let seen = if unchanged {
                    UNCHANGED
                } else {
                    "The window now reads as below, numbered afresh."
                };
                let what = match &bound.aim {
                    Aim::Element(target) => format!("{} \"{}\"", target.role.label(), target.label),
                    Aim::Spot(spot) => format!("the point ({}, {}) of the picture", spot.x, spot.y),
                };
                let output = ToolOutput::from(format!(
                    "{done} {what} in window \"{}\" of {} on {pc}. {seen} {DATA} Elements the \
                     owner can act on are numbered [n].\n\n{}",
                    window.title, window.app, summary.text
                ));
                Ok((output, unchanged))
            }
            Answer::Failed(failure) => Err(failure.describe()),
            _ => Err(String::from(
                "the window reader answered with something else",
            )),
        }
    }

    /// Runs an `act_on_desktop` call for a routine's check, which the owner's leave for the
    /// routine's tools stands behind in place of the card for the window. A press on a control
    /// that cannot be taken back fails all the same, and the act leaves the owner's OK for the
    /// window as it was.
    pub(crate) async fn act_under_leave(&self, input: &str) -> Result<ToolOutput, String> {
        let bound = self.bind(input)?;
        if bound.held_back() {
            return Err(String::from(
                "this act may send, run, delete or pay for something, which cannot be taken back, \
                 or presses a control with no words to tell, or clicks a point in a picture, so a \
                 check never does it. Leave it \
                 to the routine's task, where the owner is asked",
            ));
        }
        if self.repeats(&bound) {
            return Err(String::from(
                "this same act just changed nothing in the window, so a check does not do it \
                 again; read the window to see why",
            ));
        }
        self.act(&bound, false, false).await
    }

    pub(super) fn card(&self, call: ToolCall, bound: &Bound) -> Result<ToolCall, String> {
        let chat = &words().chat;
        let pc = (!self.others().is_empty())
            .then(|| {
                self.place_at(bound.at.as_deref())
                    .ok()
                    .map(|place| self.name_of(&place))
            })
            .flatten();
        let app = if bound.window.app.trim().is_empty() {
            &bound.window.title
        } else {
            &bound.window.app
        };
        let place = (chat.act_in)(pc.as_deref(), app);
        let called = bound.shown();
        let line = match (&bound.aim, &bound.action) {
            (Aim::Spot(_), Action::DoubleClick) => (chat.act_spot_double)(&place),
            (Aim::Spot(_), _) => (chat.act_spot)(&place),
            (_, Action::Press) => (chat.act_press)(&place, &called),
            (_, Action::DoubleClick) => (chat.act_double_click)(&place, &called),
            (_, Action::SetText(_)) => (chat.act_set_text)(&place, &called),
            (_, Action::Focus) => (chat.act_focus)(&place, &called),
            (_, Action::PressKey(key)) => (chat.act_key)(&place, &called, key_name(*key)),
        };
        let mut fields = serde_json::Map::new();
        fields.insert(String::from(shown::ACT), Value::from(line));
        if let Aim::Spot(spot) = &bound.aim {
            let marked = self.marked(bound, spot).ok_or_else(|| {
                String::from(
                    "the window's picture cannot be shown to the owner, so the click was not \
                     asked for; take a new picture and aim in it",
                )
            })?;
            fields.insert(String::from(shown::SPOT), Value::from(marked));
        }
        if let Action::SetText(text) = &bound.action {
            fields.insert(String::from(shown::TEXT), Value::from(text.clone()));
        }
        fields.insert(
            String::from(BOUND),
            serde_json::to_value(bound).unwrap_or(Value::Null),
        );
        if bound.leave.is_none()
            && !bound.window.program.is_empty()
            && matches!(bound.aim, Aim::Element(_))
        {
            fields.insert(String::from(OFFERS_APP), Value::Bool(true));
        }
        Ok(ToolCall {
            input: Value::Object(fields).to_string(),
            ..call
        })
    }

    fn aimed_in<T>(
        &self,
        bound: &Bound,
        spot: &Spot,
        then: impl FnOnce(&Shot) -> Option<T>,
    ) -> Option<T> {
        let pictures = self.pictures.lock().expect("unpoisoned");
        let pictured = pictures.iter().find(|pictured| {
            pictured.at == bound.at
                && pictured.window.id == bound.window.id
                && pictured.picture.frame == spot.frame
                && (pictured.picture.width, pictured.picture.height) == (spot.width, spot.height)
        })?;
        then(&pictured.picture)
    }

    fn marked(&self, bound: &Bound, spot: &Spot) -> Option<String> {
        self.aimed_in(bound, spot, |picture| {
            crate::desktop_spot::marked(picture, spot.x, spot.y)
        })
    }

    fn around(&self, bound: &Bound, spot: &Spot) -> Option<dotori_desktop::Around> {
        self.aimed_in(bound, spot, |picture| {
            dotori_desktop::around(picture, spot.x, spot.y)
        })
    }

    pub(super) fn allow_app(&self, bound: &Bound) -> Result<(), String> {
        let window = &bound.window;
        match self.place_at(bound.at.as_deref())? {
            Place::Here => desktop_apps::allow(&self.settings, &window.program, &window.app),
            Place::There(key) => {
                let linked = self.linked.get().expect("a PC elsewhere is linked");
                let message = json!({
                    "kind": ALLOW_APP,
                    "program": window.program,
                    "app": window.app,
                });
                if linked.hub.send(&key, message) {
                    Ok(())
                } else {
                    Err(format!(
                        "{} cannot be reached now",
                        linked.hub.name_of(&key)
                    ))
                }
            }
        }
    }
}
