use std::time::Duration;

use dotori_native::desktop::Ends;

use crate::model::Action;
use crate::model::Target;
use crate::protocol::Failure;
use crate::summary::own_name;
use crate::walk::Source;

/// How long an app has to show what an action did before the window is read again.
pub(crate) const AFTER: Duration = Duration::from_millis(500);

const NO_VALUE: Ends = Ends { head: 0, tail: 0 };

/// Finds the element `target` names under `root` again and does `action` to it, refusing when
/// what sits there now is not the element the reading saw.
pub(crate) fn act<S: Source>(
    source: &mut S,
    root: &S::Element,
    target: &Target,
    action: &Action,
) -> Result<(), Failure> {
    at(source, root, &target.path, target, action)
}

fn at<S: Source>(
    source: &mut S,
    element: &S::Element,
    path: &[u32],
    target: &Target,
    action: &Action,
) -> Result<(), Failure> {
    let Some((&index, rest)) = path.split_first() else {
        return act_on(source, element, target, action);
    };
    let index = usize::try_from(index).map_err(|_| Failure::Changed)?;
    let child = source
        .children(element, index.saturating_add(1))
        .into_iter()
        .nth(index)
        .ok_or(Failure::Changed)?;
    at(source, &child, rest, target, action)
}

fn act_on<S: Source>(
    source: &mut S,
    element: &S::Element,
    target: &Target,
    action: &Action,
) -> Result<(), Failure> {
    let node = source.node(element, NO_VALUE).ok_or(Failure::Changed)?;
    if node.role != target.role || own_name(&node) != target.name {
        return Err(Failure::Changed);
    }
    if node.states.secret && matches!(action, Action::SetText(_)) {
        return Err(Failure::Secret);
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
