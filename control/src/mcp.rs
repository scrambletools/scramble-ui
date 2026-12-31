//! An MCP server on stdin and stdout, as `sample --mcp`: it passes each call on to the running app, and starts the app when it isn't running.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    InitializeRequestParams, InitializeResult, ListToolsResult, PaginatedRequestParams,
    ProgressNotificationParam, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use scramble_system::App;
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::Error;
use crate::channel::{Address, Client};

const START: Duration = Duration::from_secs(20);

type Notes = UnboundedSender<(String, Option<f64>)>;

/// Serves until stdin closes. A model reads `instructions` first.
pub fn run(app: &App, version: &str, instructions: &str) -> io::Result<()> {
    let relay = Relay {
        client: Arc::new(Mutex::new(connect(app)?)),
        caller: Arc::default(),
        config: ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(app.name(), version))
            .with_instructions(instructions),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let service = relay.serve(rmcp::transport::stdio()).await;
        let ended = service.map_err(io::Error::other)?.waiting().await;
        ended.map(drop).map_err(io::Error::other)
    })
}

fn connect(app: &App) -> io::Result<Client> {
    let address = Address::of(app)?;
    if let Ok(client) = Client::connect(&address) {
        return Ok(client);
    }
    start()?;
    let started = Instant::now();
    loop {
        match Client::connect(&address) {
            Ok(client) => return Ok(client),
            Err(error) if started.elapsed() > START => return Err(error),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// Starts the app on its own, so that it outlives this program.
fn start() -> io::Result<()> {
    use std::process::{Command, Stdio};
    let app = std::env::current_exe()?;
    // macOS ends a sandboxed app that another sandboxed one starts, so there the system starts it.
    let bundle = app
        .ancestors()
        .find(|folder| folder.extension().is_some_and(|kind| kind == "app"));
    let mut command = match bundle {
        Some(bundle) if scramble_system::sandbox::active() => {
            let mut open = Command::new("/usr/bin/open");
            open.arg(bundle);
            open
        }
        _ => Command::new(&app),
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x8;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
        keep_pipes();
    }
    command.spawn().map(drop)
}

/// Windows would hand this program's pipes to the app, and whoever called waits until they close.
#[cfg(windows)]
#[allow(unsafe_code)]
fn keep_pipes() {
    use windows_sys::Win32::Foundation::{
        HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation,
    };
    use windows_sys::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        unsafe {
            let handle = GetStdHandle(which);
            if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

#[derive(Clone)]
struct Relay {
    client: Arc<Mutex<Client>>,
    caller: Arc<Mutex<Value>>,
    config: ServerConfig,
}

impl Relay {
    /// The outer error is a lost connection, the inner one the app's answer.
    async fn call(
        &self,
        method: &'static str,
        params: Value,
        notes: Option<Notes>,
    ) -> Result<Result<Value, Error>, ErrorData> {
        let client = self.client.clone();
        let answer = tokio::task::spawn_blocking(move || {
            let mut client = client.lock().unwrap_or_else(PoisonError::into_inner);
            client.call_noting(method, params, &mut |_, note| {
                if let (Some(notes), Some(message)) = (&notes, note["message"].as_str()) {
                    let _ = notes.send((message.to_owned(), note["share"].as_f64()));
                }
            })
        });
        let answer = answer.await.map_err(broken)?;
        answer.map_err(|error| broken(format!("lost the connection to the app: {error}")))
    }
}

fn broken(error: impl ToString) -> ErrorData {
    ErrorData::internal_error(error.to_string(), None)
}

impl ServerHandler for Relay {
    fn get_info(&self) -> ServerConfig {
        self.config.clone()
    }

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, ErrorData> {
        context.peer.set_peer_info(request.clone());
        let caller = json!({
            "name": request.client_info.name,
            "title": request.client_info.title,
            "version": request.client_info.version,
        });
        *self.caller.lock().unwrap_or_else(PoisonError::into_inner) = caller.clone();
        // A refusal is for its first call, where it is read.
        self.call("agent/hello", caller, None).await?.ok();
        self.negotiate_initialize(&request)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = self.call("tools/list", json!({}), None).await?;
        let tools = tools.map_err(|error| broken(error.message))?;
        serde_json::from_value(tools).map_err(broken)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let (notes, mut noted) = unbounded_channel::<(String, Option<f64>)>();
        let peer = context.peer.clone();
        let token = context.meta.get_progress_token();
        let forward = tokio::spawn(async move {
            // MCP's progress may only grow.
            let mut progress: f64 = 0.0;
            while let Some((message, share)) = noted.recv().await {
                let Some(token) = &token else { continue };
                progress = match share {
                    Some(share) => progress.max((share * 100.0).min(100.0)),
                    None => progress + 1.0,
                };
                let mut note = ProgressNotificationParam::new(token.clone(), progress);
                if share.is_some() {
                    note = note.with_total(100.0);
                }
                let _ = peer.notify_progress(note.with_message(message)).await;
            }
        });
        let caller = self
            .caller
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let params =
            json!({ "agent": caller, "name": request.name, "arguments": request.arguments });
        let answer = self.call("tools/call", params, Some(notes)).await;
        // The last note goes out before the answer.
        let _ = forward.await;
        let result = match answer? {
            Ok(result) => serde_json::from_value::<CallToolResult>(result).map_err(broken)?,
            Err(error) => CallToolResult::error(vec![ContentBlock::text(error.message)]),
        };
        Ok(result.into())
    }
}
