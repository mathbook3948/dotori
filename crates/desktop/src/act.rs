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
/// from what the reading saw.
pub(crate) fn act<S: Hands>(
    source: &mut S,
    root: &S::Element,
    target: &Target,
    action: &Action,
) -> Result<(), Failure> {
    if target.steps.len() != target.path.len() {
        return Err(Failure::Changed);
    }
    at(source, root, 0, target, action)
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
        && context(source, element) != near.text
    {
        return Err(Failure::Changed);
    }
    let (Some(&index), Some(step)) = (target.path.get(depth), target.steps.get(depth)) else {
        return act_on(source, element, target, action);
    };
    let node = source.node(element, NO_VALUE).ok_or(Failure::Changed)?;
    if node.role != step.role || own_name(&node) != step.name {
        return Err(Failure::Changed);
    }
    let index = usize::try_from(index).map_err(|_| Failure::Changed)?;
    let child = source
        .children(element, index.saturating_add(1))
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
    let node = source.node(element, NO_VALUE).ok_or(Failure::Changed)?;
    if node.role != target.role
        || own_name(&node) != target.name
        || label(source, element, &node) != target.label
    {
        return Err(Failure::Changed);
    }
    if node.states.secret && !matches!(action, Action::Focus) {
        return Err(Failure::Secret);
    }
    if node.role == Role::TextField && matches!(action, Action::Press) {
        return Err(Failure::NoAction(String::from(
            "a text field is never pressed, as pressing one can send what it holds; set its text \
             or move the keyboard to it instead",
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

pub(crate) fn why<S: Hands>(source: &mut S, root: &S::Element, target: &Target) -> String {
    let mut out = format!(
        "target role={:?} name={:?} label={:?} path={:?} near={:?}\n",
        target.role, target.name, target.label, target.path, target.near
    );
    let mut element_holder = vec![];
    let mut depth = 0usize;
    let mut cur: Option<S::Element> = None;
    loop {
        let element = match &cur {
            Some(e) => e,
            None => root,
        };
        if let Some(near) = &target.near
            && usize::try_from(near.depth).ok() == Some(depth)
        {
            let got = context(source, element);
            if got != near.text {
                out.push_str(&format!(
                    "near differs at {depth}: read={:?} now={:?}\n",
                    near.text, got
                ));
            }
        }
        let node = source.node(element, NO_VALUE);
        let Some(node) = node else {
            out.push_str(&format!("no node at {depth}\n"));
            return out;
        };
        let kids = source.children(element, 64);
        let names: Vec<String> = kids
            .iter()
            .filter_map(|k| source.node(k, NO_VALUE))
            .map(|n| format!("{:?}:{}", n.role, own_name(&n)))
            .collect();
        out.push_str(&format!(
            "depth {depth}: {:?} {:?} children={names:?}\n",
            node.role,
            own_name(&node)
        ));
        match (target.path.get(depth), target.steps.get(depth)) {
            (Some(&i), Some(step)) => {
                if node.role != step.role || own_name(&node) != step.name {
                    out.push_str(&format!(
                        "step differs: want {:?} {:?}\n",
                        step.role, step.name
                    ));
                }
                let Some(child) = kids.into_iter().nth(i as usize) else {
                    out.push_str("no child\n");
                    return out;
                };
                element_holder.push(());
                cur = Some(child);
                depth += 1;
            }
            _ => {
                out.push_str(&format!(
                    "leaf label now={:?}\n",
                    label(source, element, &node)
                ));
                return out;
            }
        }
    }
}
