use std::time::Duration;

use dotori_native::desktop::Ends;

use crate::model::Action;
use crate::model::Role;
use crate::model::Target;
use crate::protocol::Failure;
use crate::summary::context;
use crate::summary::label;
use crate::summary::own_name;
use crate::walk::Hands;

/// How long an app has to show what an action did before the window is read again.
pub(crate) const AFTER: Duration = Duration::from_millis(500);

const NO_VALUE: Ends = Ends { head: 0, tail: 0 };

/// Finds the element `target` names under `root` again and does `action` to it, refusing when
/// anything on the way down, the text around it, or the element and what it is called differ
/// from what the reading saw, or are gone. When the app does not answer while the element is
/// looked for, nothing is done and the answer is [`Failure::Busy`].
pub(crate) fn act<S: Hands>(
    source: &mut S,
    root: &S::Element,
    target: &Target,
    action: &Action,
) -> Result<(), Failure> {
    if target.steps.len() != target.path.len() {
        return Err(Failure::Changed);
    }
    at(source, root, 0, target, action).map_err(|failure| match failure {
        Failure::Gone => Failure::Changed,
        failure => failure,
    })
}

fn at<S: Hands>(
    source: &mut S,
    element: &S::Element,
    depth: usize,
    target: &Target,
    action: &Action,
) -> Result<(), Failure> {
    if let Some(near) = &target.near
        && usize::try_from(near.depth).ok() == Some(depth)
        && context(source, element)? != near.text
    {
        return Err(Failure::Changed);
    }
    let (Some(&index), Some(step)) = (target.path.get(depth), target.steps.get(depth)) else {
        return act_on(source, element, target, action);
    };
    let node = source.node(element, NO_VALUE)?;
    if node.role != step.role || own_name(&node) != step.name {
        return Err(Failure::Changed);
    }
    let index = usize::try_from(index).map_err(|_| Failure::Changed)?;
    let child = source
        .children(element, index.saturating_add(1))?
        .into_iter()
        .nth(index)
        .ok_or(Failure::Changed)?;
    at(source, &child, depth + 1, target, action)
}

fn act_on<S: Hands>(
    source: &mut S,
    element: &S::Element,
    target: &Target,
    action: &Action,
) -> Result<(), Failure> {
    let node = source.node(element, NO_VALUE)?;
    if node.role != target.role
        || own_name(&node) != target.name
        || label(source, element, &node)? != target.label
    {
        return Err(Failure::Changed);
    }
    if node.states.secret && !matches!(action, Action::Focus) {
        return Err(Failure::Secret);
    }
    if node.role == Role::TextField && matches!(action, Action::Press | Action::DoubleClick) {
        return Err(Failure::NoAction(String::from(
            "a text field is never pressed or double-clicked, as pressing one can send what it \
             holds; set its text or move the keyboard to it instead",
        )));
    }
    if node.states.disabled && !matches!(action, Action::Focus) {
        return Err(Failure::NoAction(String::from(
            "the element is turned off now, so it takes no action",
        )));
    }
    source.act(element, action)
}

#[cfg(test)]
#[path = "act.test.rs"]
mod tests;
