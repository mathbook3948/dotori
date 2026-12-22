//! Putting files of the PC that holds the browser into the page: finding the file input or the
//! drop target the call names, and handing the files to it.

use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::Value;
use serde_json::json;
use tokio::time;

use super::Browser;
use super::FILL_JS;
use super::POLL;
use super::SHOWN;
use super::card_waiting;
use super::owner_holds;
use super::page::Page;
use super::tool::chooser;
use crate::Tab;
use crate::fetch;
use crate::upload::Upload;

impl Browser {
    pub(super) async fn upload(&self, arguments: Value) -> Result<String, String> {
        let upload = Upload::parse(&arguments, dotori_reach::installed())?;
        if self.owner.lock().await.is_some() {
            return Err(owner_holds());
        }
        if self.card_waits() {
            return Err(card_waiting());
        }
        let (running, main) = self.open(&Tab::Main).await?;
        let _acting = main.acting.lock().await;
        self.show(&running, &main, false).await;
        let page = Page::new(&running, &main);
        self.locked_here(&page).await?;
        self.settle_pending(&page).await;
        let href = page.evaluate("location.href").await?;
        upload.on_site(href.as_str().unwrap_or_default())?;
        self.working(true);
        let put = self.put_files(&page, &upload).await;
        let shown = match put {
            Ok(()) => match page.guard().await {
                Ok(()) => page.snapshot().await,
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        };
        let stored = self.stored_secrets(&page).await;
        self.working(false);
        let shown = self.released(&shown?, &stored)?;
        Ok(format!(
            "Put into the page: {}. The page now:\n{}",
            upload.names(),
            fetch::window(&shown, 0, SHOWN)
        ))
    }

    async fn put_files(&self, page: &Page<'_>, upload: &Upload) -> Result<(), String> {
        let target = match upload.at {
            Some(at) => Some((at, file_target(page, at).await?)),
            None => None,
        };
        let chosen = match target {
            Some((_, Target::Input { node, multiple })) => {
                fits(upload, multiple)?;
                page.send(
                    "DOM.setFileInputFiles",
                    json!({ "files": upload.files, "backendNodeId": node }),
                )
                .await?;
                return page.settle().await;
            }
            Some((at, Target::Other(node))) if upload.drop => {
                return drop_files(page, at, node, &upload.files).await;
            }
            Some((at, Target::Other(node))) => {
                let (frame, _) = page.document().await?;
                let world = fresh_world(page, &frame).await?;
                let point = point_of(page, world, at, node).await?;
                let earlier = page.tab.chooser.lock().expect("unpoisoned").take();
                let opened = async {
                    page.press_at(&point).await?;
                    loop {
                        if let Some(open) = chooser(page.tab) {
                            return Ok(open);
                        }
                        time::sleep(POLL).await;
                    }
                };
                let opened: Result<Value, String> = match time::timeout(CHOOSER_WAIT, opened).await
                {
                    Ok(opened) => opened,
                    Err(_) => Err(format!(
                        "pressing [{at}] opened no file chooser, so dotori put no file in; name the file input or the drop area instead"
                    )),
                };
                if opened.is_err() {
                    let mut kept = page.tab.chooser.lock().expect("unpoisoned");
                    if kept.is_none() {
                        *kept = earlier;
                    }
                }
                opened?
            }
            None => chooser(page.tab).ok_or(NO_CHOOSER)?,
        };
        fits(
            upload,
            chosen.get("multiple").and_then(Value::as_bool) == Some(true),
        )?;
        let session = chosen
            .get("session")
            .and_then(Value::as_str)
            .unwrap_or(&page.window.session);
        let tree = page
            .running
            .cdp
            .send("Page.getFrameTree", json!({}), Some(session))
            .await?;
        let frame = chosen
            .get("frame")
            .and_then(Value::as_str)
            .unwrap_or_default();
        upload.on_site(&frame_url(&tree["frameTree"], frame).unwrap_or_default())?;
        page.running
            .cdp
            .send(
                "DOM.setFileInputFiles",
                json!({ "files": upload.files, "backendNodeId": chosen["node"] }),
                Some(session),
            )
            .await?;
        page.tab.chooser.lock().expect("unpoisoned").take();
        if page.tab.shown.load(Ordering::SeqCst) {
            self.screen.update(json!({ "picker": null }));
        }
        page.settle().await
    }
}

pub(super) async fn node_of(page: &Page<'_>, refs: i64, at: u64) -> Result<i64, String> {
    let found = page
        .send(
            "Runtime.evaluate",
            json!({
                "expression": format!("globalThis.__refs && globalThis.__refs.get({at})"),
                "contextId": refs,
                "returnByValue": false
            }),
        )
        .await?;
    let missing = || format!("[{at}] is not on the page now; read the page again");
    let object = found
        .pointer("/result/objectId")
        .and_then(Value::as_str)
        .ok_or_else(missing)?
        .to_owned();
    let described = page
        .send("DOM.describeNode", json!({ "objectId": object }))
        .await;
    let _ = page
        .send("Runtime.releaseObject", json!({ "objectId": object }))
        .await;
    described?
        .pointer("/node/backendNodeId")
        .and_then(Value::as_i64)
        .ok_or_else(missing)
}

fn frame_url(tree: &Value, frame: &str) -> Option<String> {
    if tree.pointer("/frame/id").and_then(Value::as_str) == Some(frame) {
        return tree
            .pointer("/frame/url")
            .and_then(Value::as_str)
            .map(str::to_owned);
    }
    tree.get("childFrames")
        .and_then(Value::as_array)?
        .iter()
        .find_map(|child| frame_url(child, frame))
}

enum Target {
    Input { node: i64, multiple: bool },
    Other(i64),
}

async fn file_target(page: &Page<'_>, at: u64) -> Result<Target, String> {
    let refs = page.world(false).await?;
    let node = node_of(page, refs, at).await?;
    let object = page.resolve(node, refs).await?;
    let reply = page
        .send(
            "Runtime.callFunctionOn",
            json!({
                "functionDeclaration": UPLOAD_JS,
                "objectId": object,
                "arguments": [{ "value": "control" }],
                "returnByValue": false
            }),
        )
        .await?;
    let Some(control) = reply.pointer("/result/objectId").and_then(Value::as_str) else {
        return Ok(Target::Other(node));
    };
    let described = page
        .send("DOM.describeNode", json!({ "objectId": control }))
        .await;
    let _ = page
        .send("Runtime.releaseObject", json!({ "objectId": control }))
        .await;
    let described = described?;
    let input = described
        .pointer("/node/backendNodeId")
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("[{at}] is not on the page now; read the page again"))?;
    let multiple = described
        .pointer("/node/attributes")
        .and_then(Value::as_array)
        .is_some_and(|attributes| {
            attributes.iter().step_by(2).any(|name| {
                name.as_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case("multiple"))
            })
        });
    Ok(Target::Input {
        node: input,
        multiple,
    })
}

fn fits(upload: &Upload, multiple: bool) -> Result<(), String> {
    if upload.files.len() > 1 && !multiple {
        return Err(format!(
            "the page takes one file there, and {} were named, so dotori put no file in",
            upload.files.len()
        ));
    }
    Ok(())
}

async fn point_of(page: &Page<'_>, world: i64, at: u64, node: i64) -> Result<Value, String> {
    let object = page
        .resolve(node, world)
        .await
        .map_err(|_| format!("[{at}] is not on the page now; read the page again"))?;
    let point = page
        .call_in(
            world,
            FILL_JS,
            vec![
                json!({ "value": "at" }),
                json!({ "value": null }),
                json!({ "objectId": object }),
            ],
        )
        .await?;
    if point.get("error").is_some() {
        return Err(format!(
            "[{at}] is not on the page now; read the page again"
        ));
    }
    Ok(point)
}

async fn drop_files(page: &Page<'_>, at: u64, node: i64, files: &[String]) -> Result<(), String> {
    let (frame, _) = page.document().await?;
    let world = fresh_world(page, &frame).await?;
    let point = point_of(page, world, at, node).await?;
    let (x, y) = (
        point.get("x").and_then(Value::as_f64).unwrap_or(0.0),
        point.get("y").and_then(Value::as_f64).unwrap_or(0.0),
    );
    page.pointer(x, y);
    page.call_in(world, UPLOAD_JS, vec![json!({ "value": "watch" })])
        .await?;
    let drag = |kind: &str| {
        json!({
            "type": kind,
            "x": x,
            "y": y,
            "data": { "items": [], "files": files, "dragOperationsMask": ANY_DROP }
        })
    };
    page.send("Input.dispatchDragEvent", drag("dragEnter"))
        .await?;
    page.send("Input.dispatchDragEvent", drag("dragOver"))
        .await?;
    let taken = page
        .call_in(world, UPLOAD_JS, vec![json!({ "value": "taken" })])
        .await?;
    if taken != Value::Bool(true) {
        page.send("Input.dispatchDragEvent", drag("dragCancel"))
            .await?;
        return Err(format!(
            "[{at}] does not take dropped files, so dotori dropped nothing; name the file input or the button that opens the file chooser instead"
        ));
    }
    page.send("Input.dispatchDragEvent", drag("drop")).await?;
    page.settle().await
}

pub(super) async fn fresh_world(page: &Page<'_>, frame: &str) -> Result<i64, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos())
        .unwrap_or(0);
    let made = page
        .send(
            "Page.createIsolatedWorld",
            json!({ "frameId": frame, "worldName": format!("card-{nanos}") }),
        )
        .await?;
    made.get("executionContextId")
        .and_then(Value::as_i64)
        .ok_or_else(|| String::from("the browser made no world for the card"))
}

const UPLOAD_JS: &str = include_str!("upload.js");

const CHOOSER_WAIT: Duration = Duration::from_secs(5);

const ANY_DROP: u64 = 1 | 2 | 16;

const NO_CHOOSER: &str = "the page has no file chooser open, so dotori put no file in. Name the \
                          file input, the button that opens the file chooser, or the drop area with `ref`";
