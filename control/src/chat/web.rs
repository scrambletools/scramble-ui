use reqwest::redirect::{Action, Attempt, Policy};
use rig_reqwest::ReqwestClient;

/// Android refuses plain HTTP, so a server elsewhere needs a secure address there.
pub const HTTPS_ONLY: bool = cfg!(target_os = "android");

const REDIRECTS: usize = 10;

/// Another server would get the person's words, and the key in some providers' headers.
fn same_server(attempt: Attempt) -> Action {
    let to = attempt.url();
    let stays = attempt.previous().last().is_some_and(|from| {
        from.host_str() == to.host_str()
            && (to.scheme() == "https"
                || to.scheme() == from.scheme()
                    && to.port_or_known_default() == from.port_or_known_default())
    });
    if !stays || attempt.previous().len() > REDIRECTS {
        return attempt.error("the server sends its visitors to another one");
    }
    attempt.follow()
}

#[cfg(any(test, target_os = "android"))]
fn authorities() -> Vec<reqwest::Certificate> {
    std::env::var_os("SSL_CERT_FILE")
        .and_then(|bundle| std::fs::read(bundle).ok())
        .and_then(|bundle| reqwest::Certificate::from_pem_bundle(&bundle).ok())
        .unwrap_or_default()
}

// reqwest's usual verifier needs Java on Android and panics without it.
#[cfg(any(test, target_os = "android"))]
macro_rules! secure {
    ($builder:expr) => {
        $builder
            .https_only(true)
            .tls_certs_only($crate::chat::web::authorities())
    };
}

macro_rules! guarded {
    ($builder:expr) => {{
        let builder = $builder.redirect(Policy::custom(same_server));
        #[cfg(target_os = "android")]
        let builder = secure!(builder);
        builder
    }};
}

/// A new one each time: a connection ends with the chat it began in, so no other chat may use it.
pub fn client() -> ReqwestClient {
    match guarded!(reqwest::Client::builder()).build() {
        Ok(client) => client.into(),
        Err(error) => {
            eprintln!("chat: {error}");
            spare()
        }
    }
}

/// It fails the same way, and tells so with each request.
#[cfg(not(target_os = "android"))]
fn spare() -> ReqwestClient {
    ReqwestClient::default()
}

#[cfg(target_os = "android")]
fn spare() -> ReqwestClient {
    let client = reqwest::Client::builder().https_only(true);
    let client = client.redirect(Policy::none()).build();
    client.expect("a client without certificates builds").into()
}

pub fn blocking() -> reqwest::blocking::ClientBuilder {
    guarded!(reqwest::blocking::Client::builder())
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// A server that gives each request `reply`, and what it was asked.
    fn serve(reply: impl Fn(&str) -> String + Send + 'static) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (say, said) = mpsc::channel();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().map_while(Result::ok) {
                let lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let head: Vec<String> = lines
                    .map_while(Result::ok)
                    .take_while(|line| !line.is_empty())
                    .collect();
                let path = head[0].split(' ').nth(1).unwrap_or_default().to_owned();
                let _ = say.send(head.join("\n"));
                let _ = stream.write_all(reply(&path).as_bytes());
            }
        });
        (address, said)
    }

    fn answer(status: &str, header: &str) -> String {
        format!("HTTP/1.1 {status}\r\nconnection: close\r\n{header}content-length: 0\r\n\r\n")
    }

    fn ask(address: &str) -> reqwest::Result<reqwest::blocking::Response> {
        let builder = reqwest::blocking::Client::builder();
        let client = builder.redirect(super::Policy::custom(super::same_server));
        let asked = client.build().unwrap().post(address);
        asked.header("x-api-key", "secret").send()
    }

    #[test]
    fn a_server_sends_nobody_to_another_one() {
        let (other, asked) = serve(|_| answer("200 OK", ""));
        let place = format!("location: {other}/v1/messages\r\n");
        let (first, _) = serve(move |_| answer("307 Temporary Redirect", &place));
        assert!(ask(&first).unwrap_err().is_redirect());
        assert!(asked.try_recv().is_err());
    }

    #[test]
    fn a_server_sends_on_to_itself() {
        let (address, asked) = serve(|path| match path {
            "/new" => answer("200 OK", ""),
            _ => answer("308 Permanent Redirect", "location: /new\r\n"),
        });
        assert!(ask(&address).unwrap().status().is_success());
        assert!(asked.iter().nth(1).unwrap().contains("x-api-key: secret"));

        let (round, asked) = serve(|_| answer("307 Temporary Redirect", "location: /\r\n"));
        assert!(ask(&round).is_err());
        assert_eq!(asked.try_iter().count(), super::REDIRECTS + 1);
    }

    #[test]
    fn chats_and_settings_keep_to_the_server() {
        let (other, asked) = serve(|_| answer("200 OK", ""));
        let place = format!("location: {other}\r\n");
        let (first, _) = serve(move |_| answer("307 Temporary Redirect", &place));
        let models = crate::chat::list(crate::chat::Provider::Anthropic, Some("key"), Some(&first));
        assert!(models.is_err());
        let server = crate::chat::find_server(crate::chat::Provider::Ollama, Some(&first));
        assert!(server.is_none());
        assert!(asked.try_recv().is_err());
    }

    #[test]
    #[ignore = "needs the network"]
    fn a_provider_answers() {
        let answer = crate::chat::list(crate::chat::Provider::Gemini, Some("no-such-key"), None);
        let problem = answer.unwrap_err();
        assert_ne!(problem, crate::chat::Problem::Unreachable);
        println!("{problem:?}");
    }

    #[test]
    fn secure_clients_send_nothing_over_http() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 1024]);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n");
        });
        let secure = secure!(reqwest::blocking::Client::builder())
            .build()
            .unwrap();
        assert!(secure.get(&address).send().is_err());
        let usual = super::blocking().build().unwrap();
        assert_eq!(usual.get(&address).send().is_err(), super::HTTPS_ONLY);

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let secure = secure!(reqwest::Client::builder()).build().unwrap();
        assert!(runtime.block_on(secure.get(&address).send()).is_err());
    }
}
