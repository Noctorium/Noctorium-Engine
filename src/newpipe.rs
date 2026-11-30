use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{Mutex as AsyncMutex, oneshot};

const PATIENCE: Duration = Duration::from_secs(20);

type Waiting = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

/// The Kotlin half, spoken to in lines of JSON wherever it runs.
pub struct NewPipe {
    place: Place,
    next: AtomicU64,
}

enum Place {
    /// A process of its own, started when first asked and again if it ever stops: on a computer.
    Process { java: PathBuf, lib: PathBuf, running: AsyncMutex<Option<Running>> },
    /// In the program the engine is in, which hands each line over and gives each answer back: on Android, where
    /// there is no other process to start.
    Host { ask: UnboundedSender<String>, waiting: Waiting },
}

struct Running {
    child: Child,
    stdin: ChildStdin,
    waiting: Waiting,
}

/// Gives a line of answer to whoever asked for it.
fn settle(waiting: &Waiting, line: &str) {
    let Ok(mut reply) = serde_json::from_str::<Value>(line) else { return };
    let Some(asker) = reply["id"].as_u64().and_then(|id| waiting.lock().unwrap().remove(&id)) else { return };
    let _ = asker.send(match reply["error"].as_str() {
        Some(why) => Err(why.to_owned()),
        None => Ok(reply["ok"].take()),
    });
}

impl NewPipe {
    /// `lib` is the folder of jars that `gradlew installDist` makes.
    pub fn process(java: PathBuf, lib: PathBuf) -> Self {
        Self { place: Place::Process { java, lib, running: AsyncMutex::new(None) }, next: 1.into() }
    }

    pub fn host(ask: UnboundedSender<String>) -> Self {
        Self { place: Place::Host { ask, waiting: Arc::default() }, next: 1.into() }
    }

    /// A host's answer to a line it was asked.
    pub fn answered(&self, line: &str) {
        if let Place::Host { waiting, .. } = &self.place {
            settle(waiting, line);
        }
    }

    pub async fn stop(&self) {
        if let Place::Process { running, .. } = &self.place
            && let Some(mut worker) = running.lock().await.take()
        {
            let _ = worker.child.kill().await;
        }
    }

    async fn ask(&self, mut request: Value) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        request["id"] = id.into();
        let (sender, answer) = oneshot::channel();
        let waiting = match &self.place {
            Place::Host { ask, waiting } => {
                waiting.lock().unwrap().insert(id, sender);
                if ask.send(request.to_string()).is_err() {
                    waiting.lock().unwrap().remove(&id);
                    return Err("the engine is closed".into());
                }
                waiting.clone()
            }
            Place::Process { java, lib, running } => {
                let mut running = running.lock().await;
                let alive = running.as_mut().is_some_and(|r| matches!(r.child.try_wait(), Ok(None)));
                if !alive {
                    *running = Some(start(java, lib)?);
                }
                let worker = running.as_mut().expect("just started");
                worker.waiting.lock().unwrap().insert(id, sender);
                if let Err(e) = worker.stdin.write_all(format!("{request}\n").as_bytes()).await {
                    worker.waiting.lock().unwrap().remove(&id);
                    return Err(format!("the NewPipe worker stopped: {e}"));
                }
                worker.waiting.clone()
            }
        };
        match tokio::time::timeout(PATIENCE, answer).await {
            Ok(Ok(reply)) => reply,
            Ok(Err(_)) => Err("the NewPipe worker stopped".into()),
            Err(_) => {
                waiting.lock().unwrap().remove(&id);
                Err("NewPipe took too long".into())
            }
        }
    }

    pub async fn search(&self, provider: &str, query: &str) -> Result<Value, String> {
        self.ask(json!({ "op": "search", "provider": provider, "query": query })).await
    }

    pub async fn resolve(&self, url: &str) -> Result<Value, String> {
        self.ask(json!({ "op": "resolve", "url": url })).await
    }

    pub async fn suggest(&self, query: &str) -> Result<Value, String> {
        self.ask(json!({ "op": "suggest", "query": query })).await
    }
}

fn start(java: &std::path::Path, lib: &std::path::Path) -> Result<Running, String> {
    let mut child = quiet(java)
        // Serial collector and the quick compiler: ready at once, and small, for a worker that mostly waits.
        .args(["-XX:+UseSerialGC", "-XX:TieredStopAtLevel=1", "-Xmx256m", "-cp"])
        .arg(lib.join("*"))
        .arg("app.noctorium.engine.MainKt")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("the NewPipe worker could not start: {e}"))?;
    let waiting: Waiting = Arc::default();
    let stdin = child.stdin.take().expect("piped");
    let mut lines = BufReader::new(child.stdout.take().expect("piped")).lines();
    let answers = waiting.clone();
    tokio::spawn(async move {
        while let Ok(Some(line)) = lines.next_line().await {
            settle(&answers, &line);
        }
        // It stopped: dropping the senders tells everyone still waiting.
        answers.lock().unwrap().clear();
    });
    Ok(Running { child, stdin, waiting })
}

/// A program run without a console window of its own flashing up on Windows.
pub fn quiet(program: &std::path::Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    command
}

#[cfg(test)]
mod tests {
    use super::NewPipe;
    use serde_json::Value;

    #[tokio::test]
    async fn a_host_is_asked_and_its_answers_find_their_askers() {
        let (ask, mut asked) = tokio::sync::mpsc::unbounded_channel();
        let newpipe = NewPipe::host(ask);
        let answers = async {
            let lines = [asked.recv().await.unwrap(), asked.recv().await.unwrap()];
            // In the other order, with noise between: each still reaches its own.
            for line in lines.iter().rev() {
                let request: Value = serde_json::from_str(line).unwrap();
                newpipe.answered("not json");
                newpipe.answered(r#"{"id":999,"ok":1}"#);
                newpipe.answered(&match request["op"].as_str() {
                    Some("resolve") => format!(r#"{{"id":{},"error":"gone"}}"#, request["id"]),
                    _ => format!(r#"{{"id":{},"ok":["a"]}}"#, request["id"]),
                });
            }
        };
        let (resolved, suggested, ()) = tokio::join!(newpipe.resolve("u"), newpipe.suggest("q"), answers);
        assert_eq!(resolved, Err("gone".into()));
        assert_eq!(suggested, Ok(serde_json::json!(["a"])));
        drop(asked);
        assert_eq!(newpipe.suggest("q").await, Err("the engine is closed".into()));
    }
}
