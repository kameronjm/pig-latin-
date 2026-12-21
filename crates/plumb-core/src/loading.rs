//! `LoadingTools`: the MCP tool handler for a model that is still being opened (v0.5.0). The
//! server answers `initialize`, `ping` and `tools/list` at once, and a call waits for the model.

use crate::tools::{tool_defs, INSTRUCTIONS, SERVER_NAME, SERVER_VERSION};
use crate::{CoreError, PlumbTools, Session};
use plumb_mcp::{ToolDef, ToolHandler, ToolResult};
use serde_json::Value;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How long a tool call waits for the model before it reports that the model is still loading.
pub const LOAD_WAIT: Duration = Duration::from_secs(50);
/// Stack size of the thread that reads the model, for deeply nested files.
const LOAD_STACK: usize = 8 << 20;
/// The reason given when the loader stops without a result (a panic in the loader).
const STOPPED: &str = "the file could not be read (the reader stopped unexpectedly)";

/// Where the load stands.
enum State {
    /// The loader thread runs; its result comes through this channel.
    Loading(Receiver<Result<Session, String>>),
    /// The model is open.
    Ready(Box<PlumbTools>),
    /// The load failed; the text is the reason, without the `cannot open` prefix.
    Failed(String),
}

/// The four tools over a model that is opened on a thread of its own.
pub struct LoadingTools {
    name: String,
    started: Instant,
    wait: Duration,
    state: State,
}

impl LoadingTools {
    /// Opens the Revit or IFC file at `path` on a loading thread, named by the path as given.
    pub fn open(path: impl AsRef<Path>) -> LoadingTools {
        let path = path.as_ref().to_path_buf();
        let name = path.display().to_string();
        LoadingTools::start(name, move || Session::open(&path))
    }

    /// Runs `load` on a thread of its own and returns at once. `name` is used in error messages.
    pub fn start<F>(name: impl Into<String>, load: F) -> LoadingTools
    where
        F: FnOnce() -> Result<Session, CoreError> + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("plumb-load".to_string())
            .stack_size(LOAD_STACK)
            .spawn(move || {
                // A panic in `load` drops `tx` while unwinding, which the receiver reads as a
                // stopped reader.
                let _ = tx.send(load().map_err(|e| e.to_string()));
            });
        let state = match spawned {
            Ok(_) => State::Loading(rx),
            Err(e) => State::Failed(format!("cannot start a thread to read it: {e}")),
        };
        LoadingTools {
            name: name.into(),
            started: Instant::now(),
            wait: LOAD_WAIT,
            state,
        }
    }

    /// Sets how long a call waits for the model, instead of `LOAD_WAIT`.
    pub fn with_wait(mut self, wait: Duration) -> LoadingTools {
        self.wait = wait;
        self
    }

    /// Waits for the load to end, however long it takes, and gives the tools, or the
    /// `cannot open` error of a failed load.
    pub fn finish(&mut self) -> Result<&mut PlumbTools, String> {
        self.settle(None);
        match &mut self.state {
            State::Ready(tools) => Ok(&mut **tools),
            State::Failed(reason) => Err(format!("cannot open '{}': {reason}", self.name)),
            State::Loading(_) => unreachable!("settle(None) waits until the load ends"),
        }
    }

    /// Takes the loader's result if it has arrived, waiting up to `timeout` (`None`: for ever).
    fn settle(&mut self, timeout: Option<Duration>) {
        let outcome = match &self.state {
            State::Loading(rx) => match timeout {
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(timeout) => rx.recv_timeout(timeout),
            },
            _ => return,
        };
        match outcome {
            Ok(Ok(session)) => self.state = State::Ready(Box::new(PlumbTools::new(session))),
            Ok(Err(reason)) => self.state = State::Failed(reason),
            Err(RecvTimeoutError::Disconnected) => self.state = State::Failed(STOPPED.to_string()),
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

impl ToolHandler for LoadingTools {
    /// Name reported in serverInfo, as for `PlumbTools`.
    fn server_name(&self) -> String {
        SERVER_NAME.to_string()
    }

    /// Version reported in serverInfo, as for `PlumbTools`.
    fn server_version(&self) -> String {
        SERVER_VERSION.to_string()
    }

    /// Instructions returned from `initialize`, as for `PlumbTools`.
    fn instructions(&self) -> Option<String> {
        Some(INSTRUCTIONS.to_string())
    }

    /// The four tools, as for `PlumbTools`.
    fn tools(&self) -> Vec<ToolDef> {
        tool_defs()
    }

    /// Runs a tool once the model is open. Waits up to `wait` from the start of the call.
    fn call(&mut self, name: &str, arguments: Value) -> ToolResult {
        self.settle(Some(self.wait));
        match &mut self.state {
            State::Ready(tools) => tools.call(name, arguments),
            State::Failed(reason) => {
                ToolResult::error(format!("cannot open '{}': {reason}", self.name))
            }
            State::Loading(_) => ToolResult::error(format!(
                "'{}' is still loading after {} s. Large Revit files can take minutes; call the tool again.",
                self.name,
                self.started.elapsed().as_secs()
            )),
        }
    }
}
