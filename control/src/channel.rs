//! How other programs call the running app: JSON-RPC 2.0, a line for each request and each answer, on a socket or a named pipe that only the person can use.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

use interprocess::local_socket::{ListenerOptions, Name, Stream, prelude::*};
use scramble_system::App;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Call, Error, code};

const LONGEST: usize = 64 << 20;

/// Where the channel is.
#[derive(Debug, Clone)]
pub struct Address {
    name: Name<'static>,
    file: Option<PathBuf>,
}

impl Address {
    /// The app's address for this person; a build that is not for release has its own.
    pub fn of(app: &App) -> io::Result<Self> {
        #[cfg(unix)]
        {
            let none = || io::Error::new(io::ErrorKind::NotFound, "no folder for a socket");
            Self::at(app.runtime_dir().ok_or_else(none)?.join("control.sock"))
        }
        #[cfg(windows)]
        {
            let user = std::env::var("USERNAME").unwrap_or_default();
            Self::named(format!("{}-{user}-control", app.folder()))
        }
    }

    #[cfg(unix)]
    fn at(file: PathBuf) -> io::Result<Self> {
        use interprocess::local_socket::{GenericFilePath, ToFsName};
        Ok(Self {
            name: file.clone().to_fs_name::<GenericFilePath>()?,
            file: Some(file),
        })
    }

    #[cfg(windows)]
    fn named(name: String) -> io::Result<Self> {
        use interprocess::local_socket::{GenericNamespaced, ToNsName};
        Ok(Self {
            name: name.to_ns_name::<GenericNamespaced>()?,
            file: None,
        })
    }
}

/// Hands each request to `on_call`, on threads of its own. Only the one running copy of an app may serve, as it takes the address over.
pub fn serve(address: Address, on_call: impl Fn(Call) + Send + Sync + 'static) -> io::Result<()> {
    #[cfg(unix)]
    if let Some(folder) = address.file.as_ref().and_then(|file| file.parent()) {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
    }
    let listener = ListenerOptions::new()
        .name(address.name)
        .try_overwrite(true)
        .create_sync()?;
    #[cfg(unix)]
    if let Some(file) = &address.file {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600))?;
    }
    let on_call = Arc::new(on_call);
    let thread = |name: &str| std::thread::Builder::new().name(name.into());
    thread("control").spawn(move || {
        for stream in listener.incoming().flatten() {
            let on_call = Arc::clone(&on_call);
            let _ = thread("control-client").spawn(move || {
                let _ = answer_all(stream, &*on_call);
            });
        }
    })?;
    Ok(())
}

fn answer_all(stream: Stream, on_call: &dyn Fn(Call)) -> io::Result<()> {
    let mut lines = BufReader::new(&stream);
    let mut line = Vec::new();
    loop {
        line.clear();
        let most = LONGEST as u64 + 1;
        if (&mut lines).take(most).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if line.len() > LONGEST {
            return Err(io::Error::other("the request is too long"));
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let answer = answer(&line, on_call, &mut |note| {
            let _ = write_line(&stream, &note);
        });
        if let Some(answer) = answer {
            write_line(&stream, &answer)?;
        }
    }
}

fn write_line(mut stream: &Stream, message: &Value) -> io::Result<()> {
    let mut line = message.to_string();
    line.push('\n');
    stream.write_all(line.as_bytes())?;
    stream.flush()
}

/// The answer to a request, or `None` for a notification, which gets none.
fn answer(line: &[u8], on_call: &dyn Fn(Call), on_note: &mut dyn FnMut(Value)) -> Option<Value> {
    #[derive(Deserialize)]
    struct Request {
        jsonrpc: Option<String>,
        id: Option<Value>,
        method: Option<String>,
        #[serde(default)]
        params: Value,
    }
    let request: Request = match serde_json::from_slice(line) {
        Ok(request) => request,
        Err(error) => {
            let error = Error::new(code::PARSE_ERROR, error.to_string());
            return Some(response(&Value::Null, Err(error)));
        }
    };
    let invalid = |message| {
        let id = request.id.as_ref().unwrap_or(&Value::Null);
        Some(response(
            id,
            Err(Error::new(code::INVALID_REQUEST, message)),
        ))
    };
    if request.jsonrpc.as_deref() != Some("2.0") {
        return invalid("jsonrpc must be \"2.0\"");
    }
    let Some(method) = request.method else {
        return invalid("no method");
    };
    let (call, pending) = Call::new(method, request.params);
    on_call(call);
    let outcome = pending.wait(on_note);
    Some(response(&request.id?, outcome))
}

fn response(id: &Value, outcome: Result<Value, Error>) -> Value {
    match outcome {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
    }
}

/// A connection to the running app.
pub struct Client {
    stream: BufReader<Stream>,
    next_id: u64,
}

impl Client {
    pub fn connect(address: &Address) -> io::Result<Self> {
        Ok(Self {
            stream: BufReader::new(Stream::connect(address.name.clone())?),
            next_id: 1,
        })
    }

    /// Waits for the answer. The outer error is the connection's, the inner one the app's.
    pub fn call(&mut self, method: &str, params: Value) -> io::Result<Result<Value, Error>> {
        self.call_noting(method, params, &mut |_, _| {})
    }

    /// As [`Client::call`], with what the app says before its answer.
    pub fn call_noting(
        &mut self,
        method: &str,
        params: Value,
        on_note: &mut dyn FnMut(&str, Value),
    ) -> io::Result<Result<Value, Error>> {
        #[derive(Deserialize)]
        struct Reply {
            id: Value,
            result: Option<Value>,
            error: Option<Error>,
        }
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        write_line(self.stream.get_ref(), &request)?;
        let reply = loop {
            let mut line = String::new();
            if self.stream.read_line(&mut line)? == 0 {
                let closed = "the app closed the control channel";
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, closed));
            }
            let message: Value = serde_json::from_str(&line)?;
            match (message.get("id"), message["method"].as_str()) {
                (None, Some(method)) => on_note(method, message["params"].clone()),
                _ => break serde_json::from_value::<Reply>(message)?,
            }
        };
        if reply.id != id {
            return Err(io::Error::other("the answer is for another request"));
        }
        Ok(match reply.error {
            Some(error) => Err(error),
            None => Ok(reply.result.unwrap_or_default()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place {
        address: Address,
        _folder: tempfile::TempDir,
    }

    fn place() -> Place {
        let folder = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        let address = Address::at(folder.path().join("sample/control.sock"));
        #[cfg(windows)]
        let address = Address::named(format!(
            "scramble-control-{}",
            folder.path().file_name().unwrap().display()
        ));
        Place {
            address: address.unwrap(),
            _folder: folder,
        }
    }

    fn echo(call: Call) {
        match call.method.as_str() {
            "echo" => call.reply(Ok(call.params.clone())),
            "slow" => {
                call.note("waiting", json!({ "message": "one" }));
                call.note("waiting", json!({ "message": "two" }));
                call.reply(Ok(json!("done")));
            }
            "fail" => call.reply(Err(Error::new(code::INVALID_PARAMS, "no"))),
            "drop" => {}
            _ => call.unknown(),
        }
    }

    #[test]
    fn calls_are_answered_in_order_on_one_connection() {
        let place = place();
        serve(place.address.clone(), echo).unwrap();
        let mut client = Client::connect(&place.address).unwrap();
        for n in 0..5 {
            let answer = client.call("echo", json!({ "n": n })).unwrap();
            assert_eq!(answer, Ok(json!({ "n": n })));
        }
        let mut fails = |method| client.call(method, Value::Null).unwrap().unwrap_err().code;
        assert_eq!(fails("fail"), code::INVALID_PARAMS);
        assert_eq!(fails("nope"), code::METHOD_NOT_FOUND);
        assert_eq!(fails("drop"), code::NO_ANSWER);
    }

    #[test]
    fn calls_are_answered_from_other_threads() {
        let place = place();
        serve(place.address.clone(), |call| {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(20));
                call.reply(Ok(json!("later")));
            });
        })
        .unwrap();
        let mut first = Client::connect(&place.address).unwrap();
        let mut second = Client::connect(&place.address).unwrap();
        assert_eq!(first.call("a", Value::Null).unwrap(), Ok(json!("later")));
        assert_eq!(second.call("b", Value::Null).unwrap(), Ok(json!("later")));
    }

    #[test]
    fn notes_come_before_the_answer() {
        let place = place();
        serve(place.address.clone(), echo).unwrap();
        let mut client = Client::connect(&place.address).unwrap();
        let mut notes = Vec::new();
        let answer = client.call_noting("slow", Value::Null, &mut |method, params| {
            notes.push(format!("{method}: {}", params["message"]));
        });
        assert_eq!(answer.unwrap(), Ok(json!("done")));
        assert_eq!(notes, ["waiting: \"one\"", "waiting: \"two\""]);
        assert_eq!(client.call("echo", json!(1)).unwrap(), Ok(json!(1)));
    }

    #[cfg(unix)]
    #[test]
    fn a_new_copy_takes_over_from_one_that_is_gone_and_only_the_person_can_connect() {
        use std::os::unix::fs::PermissionsExt;
        let place = place();
        let file = place.address.file.clone().unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        drop(std::os::unix::net::UnixListener::bind(&file).unwrap());
        assert!(Client::connect(&place.address).is_err());
        serve(place.address.clone(), echo).unwrap();
        assert!(Client::connect(&place.address).is_ok());
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn bad_requests_get_errors_and_notifications_nothing() {
        let on_call = |call: Call| call.reply(Ok(json!(true)));
        let ask = |line: &str| answer(line.as_bytes(), &on_call, &mut |_| {});
        let code_of = |line: &str| ask(line).unwrap()["error"]["code"].clone();
        assert_eq!(code_of("{not json"), code::PARSE_ERROR);
        assert_eq!(code_of(r#"{"id":1,"method":"x"}"#), code::INVALID_REQUEST);
        assert_eq!(
            code_of(r#"{"jsonrpc":"2.0","id":2}"#),
            code::INVALID_REQUEST
        );
        let answered = ask(r#"{"jsonrpc":"2.0","id":"a","method":"x"}"#).unwrap();
        assert_eq!(answered["id"], "a");
        assert_eq!(answered["result"], true);
        assert!(ask(r#"{"jsonrpc":"2.0","method":"x"}"#).is_none());
    }
}
