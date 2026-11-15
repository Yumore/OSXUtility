use super::{ChatExtensionRenderKind, ChatExtensionRenderRequest, ChatExtensionRenderResult};
use crate::cli::session::ExtensionSessionCell;
use crate::extensions::{RegisteredRenderer, RegisteredRendererKind};
use serde_json::{json, Value};

const MAX_RENDER_TEXT_BYTES: usize = 1024 * 1024;

pub(crate) fn render_extension_request(
    extension_session: &ExtensionSessionCell,
    request: &ChatExtensionRenderRequest,
) -> Option<ChatExtensionRenderResult> {
    let snapshot = extension_session.lock().ok()?.snapshot_arc()?;
    if !snapshot.is_active() {
        return None;
    }
    let input = serde_json::to_string(&request.payload).ok()?;
    if input.len() > MAX_RENDER_TEXT_BYTES {
        return None;
    }
    let kind = upstream_kind(request.kind);
    let renderers = snapshot.renderers_of(kind);
    match request.kind {
        ChatExtensionRenderKind::Markdown => {
            let input = request
                .payload
                .get("markdown")
                .and_then(Value::as_str)?
                .to_owned();
            Some(ChatExtensionRenderResult {
                key: request.key.clone(),
                text: transform_markdown_chain(&snapshot, &input),
                markdown: true,
            })
        }
        ChatExtensionRenderKind::Message | ChatExtensionRenderKind::Entry => {
            for renderer in &renderers {
                let Some(value) = invoke_renderer(renderer, &input) else {
                    continue;
                };
                if request.kind == ChatExtensionRenderKind::Message
                    && value.get("markdown").and_then(Value::as_bool) == Some(true)
                {
                    if let Some(text) = value.get("text").and_then(Value::as_str) {
                        if text.len() <= MAX_RENDER_TEXT_BYTES {
                            return Some(ChatExtensionRenderResult {
                                key: request.key.clone(),
                                text: transform_markdown_chain(&snapshot, text),
                                markdown: true,
                            });
                        }
                    }
                }
                if let Some(lines) = value.get("lines").and_then(Value::as_array) {
                    let text = lines
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("\n");
                    if text.len() <= MAX_RENDER_TEXT_BYTES {
                        return Some(ChatExtensionRenderResult {
                            key: request.key.clone(),
                            text,
                            markdown: false,
                        });
                    }
                }
                if let Some(text) = value.get("text").and_then(Value::as_str) {
                    if text.len() <= MAX_RENDER_TEXT_BYTES {
                        let markdown = value.get("markdown").and_then(Value::as_bool) == Some(true);
                        return Some(ChatExtensionRenderResult {
                            key: request.key.clone(),
                            text: if markdown && request.kind == ChatExtensionRenderKind::Message {
                                transform_markdown_chain(&snapshot, text)
                            } else {
                                text.to_owned()
                            },
                            markdown,
                        });
                    }
                }
            }
            None
        }
    }
}

fn transform_markdown_chain(snapshot: &crate::extensions::RegistrySnapshot, raw: &str) -> String {
    let mut current = raw.to_owned();
    for renderer in snapshot.renderers_of(RegisteredRendererKind::Markdown) {
        let Ok(payload) = serde_json::to_string(&json!({ "markdown": current })) else {
            break;
        };
        if payload.len() > MAX_RENDER_TEXT_BYTES {
            break;
        }
        let Some(value) = invoke_renderer(&renderer, &payload) else {
            break;
        };
        let Some(next) = value.get("markdown").and_then(Value::as_str) else {
            break;
        };
        if next.len() > MAX_RENDER_TEXT_BYTES {
            break;
        }
        current = next.to_owned();
    }
    current
}

fn upstream_kind(kind: ChatExtensionRenderKind) -> RegisteredRendererKind {
    match kind {
        ChatExtensionRenderKind::Markdown => RegisteredRendererKind::Markdown,
        ChatExtensionRenderKind::Message => RegisteredRendererKind::Message,
        ChatExtensionRenderKind::Entry => RegisteredRendererKind::Entry,
    }
}

fn invoke_renderer(renderer: &RegisteredRenderer, input: &str) -> Option<Value> {
    let output = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut out = crate::plugin_sdk::StbString::empty();
        let rc = (renderer.render_fn)(
            crate::plugin_sdk::StbStringRef::from_str(input),
            &mut out as *mut crate::plugin_sdk::StbString,
            renderer.user_data,
        );
        // SAFETY: the callback transfers its output buffer to its producer;
        // reclaim it through that same plugin's free callback exactly once.
        let out = unsafe {
            crate::plugin_sdk::callbacks::OwnedString::from_raw(
                out,
                Some(renderer.plugin_free_string),
            )
        };
        (rc == 0).then(|| out.to_string_lossy())
    }))
    .ok()??;
    if output.len() > MAX_RENDER_TEXT_BYTES {
        return None;
    }
    serde_json::from_str(&output).ok()
}
