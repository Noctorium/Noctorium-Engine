//! The engine as lines of JSON, for a program in another language: over stdin and stdout on a computer, over JNI on
//! Android. The README has the requests.

use crate::{Engine, Provider, Track};
use serde_json::{Value, json};
use std::sync::Arc;

/// Finds the first result's audio while the list is being read, which is what makes choosing it instant.
pub fn ready(engine: &Arc<Engine>, track: &Track) {
    let (engine, track) = (engine.clone(), track.clone());
    tokio::spawn(async move { engine.resolve_track(&track).await });
}

/// Answers one line, through `emit` once or, for a search, as each service answers. Nothing for what is not a request.
pub async fn request(engine: &Arc<Engine>, text: &str, emit: &(dyn Fn(Value) + Send + Sync)) {
    let Ok(request) = serde_json::from_str::<Value>(text) else { return };
    let id = request["id"].clone();
    emit(match answer(engine, &id, &request, emit).await {
        Ok(ok) => json!({ "id": id, "ok": ok }),
        Err(why) => json!({ "id": id, "error": why }),
    });
}

async fn answer(engine: &Arc<Engine>, id: &Value, request: &Value, emit: &(dyn Fn(Value) + Send + Sync)) -> Result<Value, String> {
    let text = |name: &str| request[name].as_str().ok_or(format!("{name} is missing"));
    match text("op")? {
        "search" => {
            let providers = match &request["providers"] {
                Value::Null => Provider::ALL.to_vec(),
                named => serde_json::from_value(named.clone()).map_err(|e| e.to_string())?,
            };
            let found = engine.search(text("query")?, &providers, |so_far| emit(json!({ "id": id, "partly": so_far }))).await?;
            if let Some(first) = found.first() {
                ready(engine, first);
            }
            Ok(json!(found))
        }
        "suggest" => Ok(json!(engine.suggest(text("query")?).await?)),
        // Also how a queue gets its next song ready: ask, and ignore the answer.
        "resolve" if !request["track"].is_null() => {
            let track: Track = serde_json::from_value(request["track"].clone()).map_err(|e| e.to_string())?;
            Ok(json!(engine.resolve_track(&track).await?))
        }
        "resolve" => Ok(json!(engine.resolve(text("url")?).await?)),
        "forget" => {
            match request["url"].as_str() {
                Some(url) => engine.forget(url),
                None => engine.forget_all(),
            }
            Ok(json!(true))
        }
        op => Err(format!("Unknown op {op}")),
    }
}
