//! `LoadingTools`: the MCP tool handler of `plumb mcp` (v0.5.0). The server answers `initialize`,
//! `ping` and `tools/list` at once, a call waits for a model that is still being opened, and the
//! `open` tool opens another one.

use crate::tools::{tool_defs, INSTRUCTIONS, SERVER_NAME, SERVER_VERSION};
use crate::{CoreError, PlumbTools, Session};
use plumb_mcp::{ToolDef, ToolHandler, ToolResult};
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How long a tool call waits for the model before it reports that the model is still loading.
pub const LOAD_WAIT: Duration = Duration::from_secs(50);
/// Stack size of the thread that reads the model, for deeply nested files.
const LOAD_STACK: usize = 8 << 20;
/// The reason given when the loader stops without a result (a panic in the loader).
const STOPPED: &str = "the file could not be read (the reader stopped unexpectedly)";
/// A call that starts within this time after a call gave up waiting does not wait (v0.5.0).
const BATCH_WINDOW: Duration = Duration::from_secs(1);
/// The reply of the four tools when there is no model.
const NO_MODEL: &str =
    "no model is open; use open with the full path of a Revit (.rvt, .rfa) or IFC file";

/// Where the load stands.
enum State {
    /// There is no model, and none is being opened.
    Empty,
    /// The loader thread runs; its result comes through this channel.
    Loading(Receiver<Result<Session, String>>),
    /// The model is open.
    Ready(Box<PlumbTools>),
    /// The load failed; the text is the reason, without the `cannot open` prefix.
    Failed(String),
}

/// The four tools over a model that is opened on a thread of its own, and the `open` tool.
pub struct LoadingTools {
    /// The path of the model as given.
    name: String,
    /// Whether a model was given at the start.
    given: bool,
    /// Whether that model has not been replaced yet.
    first: bool,
    started: Instant,
    wait: Duration,
    /// When the last call that waited for the full `wait` gave up (v0.5.0).
    gave_up: Option<Instant>,
    /// Whether a call has been answered with the outcome of the load.
    reported: bool,
    state: State,
}

impl LoadingTools {
    /// Starts without a model: the `open` tool opens one.
    pub fn empty() -> LoadingTools {
        LoadingTools {
            given: false,
            first: false,
            ..LoadingTools::with_state(String::new(), State::Empty)
        }
    }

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
        LoadingTools::with_state(name.into(), state)
    }

    /// The tools at the start of a load.
    fn with_state(name: String, state: State) -> LoadingTools {
        LoadingTools {
            name,
            given: true,
            first: true,
            started: Instant::now(),
            wait: LOAD_WAIT,
            gave_up: None,
            reported: false,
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
            State::Empty => Err("no model is open".to_string()),
            State::Loading(_) => unreachable!("settle(None) waits until the load ends"),
        }
    }

    /// For the exit status of `plumb mcp`: waits for the load of the model given at the start and
    /// gives its `cannot open` error. `Ok` without such a model, or once `open` has replaced it.
    pub fn outcome(&mut self) -> Result<(), String> {
        if !self.first {
            return Ok(());
        }
        self.finish().map(|_| ())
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

    /// Waits up to `wait` for the model, unless a call that waited gave up less than a second ago:
    /// then this call was sent together with it, and does not wait again (v0.5.0).
    fn wait_for_model(&mut self) {
        let batched = self.gave_up.is_some_and(|at| at.elapsed() < BATCH_WINDOW);
        self.settle(Some(if batched { Duration::ZERO } else { self.wait }));
        if !batched && matches!(self.state, State::Loading(_)) {
            self.gave_up = Some(Instant::now());
        }
    }

    /// Runs one of the four tools on the open model, or says why there is none.
    fn answer(&mut self, name: &str, arguments: Value) -> ToolResult {
        self.reported |= !matches!(self.state, State::Loading(_));
        match &mut self.state {
            State::Ready(tools) => tools.call(name, arguments),
            State::Empty => ToolResult::error(NO_MODEL),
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

    /// `open`: puts another model in place of the open one and gives its summary. A path that
    /// cannot be read, and edits that would be lost, leave everything as it is.
    fn tool_open(&mut self, arguments: &Value) -> ToolResult {
        let (path, discard) = match open_arguments(arguments) {
            Ok(given) => given,
            Err(why) => return ToolResult::error(why),
        };
        // The file that is being loaded, or whose load has ended since the last call: this is the
        // call that a client repeats after it was told to wait.
        if self.name == path && !self.reported && !matches!(self.state, State::Empty) {
            self.wait_for_model();
            return self.answer("query", json!({}));
        }
        self.settle(Some(Duration::ZERO));
        if let State::Ready(tools) = &self.state {
            if tools.has_unsaved_edits() && !discard {
                return ToolResult::error(format!(
                    "'{}' has edits that are not saved; save them with edit, or use open with discard set to true to drop them",
                    self.name
                ));
            }
        }
        if let Err(e) = check_readable(Path::new(path)) {
            return ToolResult::error(format!("cannot open '{path}': {e}"));
        }
        // The old model goes first, because two large ones may not fit into memory.
        self.state = State::Empty;
        *self = LoadingTools {
            given: self.given,
            first: false,
            ..LoadingTools::open(path).with_wait(self.wait)
        };
        self.wait_for_model();
        self.answer("query", json!({}))
    }
}

/// The arguments of `open`: the path, and whether edits that are not saved may be dropped.
fn open_arguments(arguments: &Value) -> Result<(&str, bool), String> {
    let Some(object) = arguments.as_object() else {
        return Err("tool arguments must be a JSON object".to_string());
    };
    if let Some(key) = object
        .keys()
        .find(|k| !["path", "discard"].contains(&k.as_str()))
    {
        return Err(format!(
            "unknown argument '{key}' for open; it takes path and discard."
        ));
    }
    let path = match object.get("path").and_then(Value::as_str) {
        Some(path) if !path.is_empty() => path,
        _ => return Err("path must be the path of a file".to_string()),
    };
    let discard = match object.get("discard") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return Err("discard must be a boolean".to_string()),
    };
    Ok((path, discard))
}

/// Checks that a file can be read. A FIFO or a device is not touched, because opening one can wait
/// for ever; the loading thread finds out.
fn check_readable(path: &Path) -> std::io::Result<()> {
    let meta = std::fs::metadata(path)?;
    if meta.is_dir() {
        return Err(std::io::ErrorKind::IsADirectory.into());
    }
    if meta.is_file() {
        std::fs::File::open(path)?
            .take(1)
            .read_to_end(&mut Vec::new())?;
    }
    Ok(())
}

/// The `open` tool, which only `LoadingTools` has.
fn open_def() -> ToolDef {
    ToolDef {
        name: "open".to_string(),
        description: "Open a Revit (.rvt, .rfa) or IFC file and return its summary. It takes the place of the open model. A large Revit file can take minutes to read; while it is still loading, a tool says so, and should be called again.".to_string(),
        input_schema: json!({
            "type": "object",
            "description": "The file to open.",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Full path of the file."
                },
                "discard": {
                    "type": "boolean",
                    "default": false,
                    "description": "When true, edits of the open model that are not saved are dropped. Otherwise they keep the file from being opened."
                }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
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

    /// Instructions returned from `initialize`: those of `PlumbTools`, and when to use `open`.
    fn instructions(&self) -> Option<String> {
        let open = if self.given {
            "Use open to open another file in its place."
        } else {
            "No model is open yet: use open first."
        };
        Some(format!("{INSTRUCTIONS} {open}"))
    }

    /// `open`, and the four tools of `PlumbTools`.
    fn tools(&self) -> Vec<ToolDef> {
        let mut tools = vec![open_def()];
        tools.extend(tool_defs());
        tools
    }

    /// Runs a tool once the model is open. A call waits up to `wait` for the model (v0.5.0: but see
    /// `wait_for_model`).
    fn call(&mut self, name: &str, arguments: Value) -> ToolResult {
        if name == "open" {
            return self.tool_open(&arguments);
        }
        self.wait_for_model();
        self.answer(name, arguments)
    }
}
