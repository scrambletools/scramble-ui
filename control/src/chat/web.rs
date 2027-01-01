use std::net::{IpAddr, Ipv6Addr, ToSocketAddrs};
use std::sync::{Arc, OnceLock};

use reqwest::Url;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::{Action, Attempt, Policy};
use rig_reqwest::ReqwestClient;

/// Whether an address without https reaches only the person's own network.
const HOME_ONLY: bool = cfg!(target_os = "android");

const REDIRECTS: usize = 10;

fn at_home(at: IpAddr) -> bool {
    match at.to_canonical() {
        IpAddr::V4(at) => at.is_loopback() || at.is_private() || at.is_link_local(),
        IpAddr::V6(at) => {
            at == Ipv6Addr::LOCALHOST || at.is_unique_local() || at.is_unicast_link_local()
        }
    }
}

/// Gives a name's addresses in the person's own network and no others, so none can lead outside.
struct Home;

impl Resolve for Home {
    fn resolve(&self, name: Name) -> Resolving {
        let name = name.as_str().to_owned();
        Box::pin(async move {
            let found =
                tokio::task::spawn_blocking(move || (&*name, 0).to_socket_addrs()).await??;
            let home: Vec<_> = found.filter(|found| at_home(found.ip())).collect();
            if home.is_empty() {
                return Err("this server is outside your network and needs https".into());
            }
            Ok(Box::new(home.into_iter()) as Addrs)
        })
    }
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    Anywhere,
    Home,
    Secure,
}

impl Reach {
    /// An address of numbers is never looked up, so only names are left to [`Home`].
    fn of(address: Option<&str>, home_only: bool) -> Self {
        if !home_only {
            return Reach::Anywhere;
        }
        let Some(Ok(url)) = address.map(|address| Url::parse(address.trim())) else {
            return Reach::Secure;
        };
        let host = url.host_str().unwrap_or_default();
        let named = host.trim_matches(['[', ']']).parse::<IpAddr>().is_err();
        if url.scheme() == "http" && (named || is_home_number(host)) {
            Reach::Home
        } else {
            Reach::Secure
        }
    }
}

/// Whether a server at `address` was left alone because it needs https, as far as its name tells.
pub fn needs_https(address: &str) -> bool {
    HOME_ONLY && looks_outside(address)
}

fn looks_outside(address: &str) -> bool {
    let Ok(url) = Url::parse(address.trim()) else {
        return false;
    };
    let host = url.host_str().unwrap_or_default();
    let named = host.contains('.') && !host.ends_with(".local") && !host.ends_with(".localhost");
    url.scheme() == "http" && (named || host.contains(':')) && !is_home_number(host)
}

fn is_home_number(host: &str) -> bool {
    let number = host.trim_matches(['[', ']']).parse();
    number.is_ok_and(at_home)
}

macro_rules! guarded {
    ($builder:expr, $reach:expr) => {{
        let builder = $builder.redirect(Policy::custom(same_server));
        // reqwest's usual verifier needs Java on Android and panics without it.
        #[cfg(target_os = "android")]
        let builder = builder.tls_certs_only(authorities());
        match $reach {
            Reach::Anywhere => builder,
            Reach::Home => builder.no_proxy().dns_resolver(Arc::new(Home)),
            Reach::Secure => builder.https_only(true),
        }
    }};
}

#[cfg(target_os = "android")]
fn authorities() -> Vec<reqwest::Certificate> {
    std::env::var_os("SSL_CERT_FILE")
        .and_then(|bundle| std::fs::read(bundle).ok())
        .and_then(|bundle| reqwest::Certificate::from_pem_bundle(&bundle).ok())
        .unwrap_or_default()
}

pub fn client(address: Option<&str>) -> ReqwestClient {
    static CLIENTS: [OnceLock<ReqwestClient>; 3] = [const { OnceLock::new() }; 3];
    let reach = Reach::of(address, HOME_ONLY);
    CLIENTS[reach as usize]
        .get_or_init(
            || match guarded!(reqwest::Client::builder(), reach).build() {
                Ok(client) => client.into(),
                // This one gives the error with each request.
                Err(error) => {
                    eprintln!("chat: {error}");
                    ReqwestClient::default()
                }
            },
        )
        .clone()
}

pub fn blocking(address: Option<&str>) -> reqwest::blocking::ClientBuilder {
    let reach = Reach::of(address, HOME_ONLY);
    guarded!(reqwest::blocking::Client::builder(), reach)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    use super::*;

    /// A server that gives `reply` to each request, and its requests.
    fn serve(reply: String) -> (String, mpsc::Receiver<String>) {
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
                let _ = say.send(head.join("\n"));
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        (address, said)
    }

    fn ok() -> String {
        "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: 0\r\n\r\n".to_owned()
    }

    fn sent_to(place: &str) -> String {
        format!(
            "HTTP/1.1 307 Temporary Redirect\r\nconnection: close\r\nlocation: {place}\r\ncontent-length: 0\r\n\r\n"
        )
    }

    fn reaches(address: &str, reach: Reach) -> bool {
        let client = guarded!(reqwest::blocking::Client::builder(), reach);
        client.build().unwrap().get(address).send().is_ok()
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
    fn only_numbers_of_ones_own_network_are_at_home() {
        let of = |address| Reach::of(Some(address), true);
        for home in [
            "http://127.0.0.1:11434",
            "http://10.0.2.2:11434/v1",
            "http://172.31.0.4",
            " http://192.168.4.61:11434 ",
            "http://169.254.7.7",
            "http://[::1]:8080/v1",
            "http://[fd12:3456::1]",
            "http://[fe80::1]",
            "http://[::ffff:192.168.1.2]",
        ] {
            assert_eq!(of(home), Reach::Home, "{home}");
        }
        for outside in [
            "http://8.8.8.8:11434",
            "http://172.32.0.1",
            "http://192.169.0.1",
            "http://100.64.0.1",
            "http://0.0.0.0:11434",
            "http://134744072",
            "http://0x08080808/",
            "http://[2606:4700::1111]",
            "http://[::ffff:8.8.8.8]",
            "https://192.168.4.61",
            "https://ai.example.com",
            "ftp://192.168.4.61",
            "192.168.4.61",
            "",
        ] {
            assert_eq!(of(outside), Reach::Secure, "{outside}");
        }
        assert_eq!(Reach::of(None, true), Reach::Secure);
        assert_eq!(Reach::of(Some("http://8.8.8.8"), false), Reach::Anywhere);
    }

    #[test]
    fn a_note_asks_for_https_outside() {
        for outside in [
            "http://ai.example.com",
            "http://8.8.8.8",
            "http://[2606:4700::1111]:80",
        ] {
            assert!(looks_outside(outside), "{outside}");
        }
        for not in [
            "https://ai.example.com",
            "http://192.168.4.61:11434",
            "http://studio.local:11434",
            "http://studio:11434",
            "http://[fe80::1]",
            "studio",
            "",
        ] {
            assert!(!looks_outside(not), "{not}");
        }
        assert_eq!(needs_https("http://8.8.8.8"), HOME_ONLY);
    }

    #[test]
    fn names_are_at_home_by_what_they_lead_to() {
        let (address, asked) = serve(ok());
        let named = address.replace("127.0.0.1", "localhost");
        assert_eq!(Reach::of(Some(&named), true), Reach::Home);
        assert!(reaches(&named, Reach::Home));
        assert!(asked.recv().unwrap().starts_with("GET / "));
        assert!(!reaches(&address, Reach::Secure));
        assert!(asked.try_recv().is_err());

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let client = guarded!(reqwest::Client::builder(), Reach::Secure);
        let client = client.build().unwrap();
        assert!(runtime.block_on(client.get(&address).send()).is_err());
        assert!(asked.try_recv().is_err());
    }

    #[test]
    fn a_name_that_leads_outside_is_refused() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let leads = |name: &str| runtime.block_on(Home.resolve(name.parse().unwrap()));
        assert!(leads("localhost").unwrap().all(|at| at.ip().is_loopback()));
        assert!(leads("8.8.8.8").is_err());
    }

    #[test]
    fn a_server_sends_nobody_to_another_one() {
        for reach in [Reach::Anywhere, Reach::Home] {
            let (other, asked) = serve(ok());
            let (first, _) = serve(sent_to(&format!("{other}/api/chat")));
            assert!(!reaches(&first, reach));
            assert!(asked.try_recv().is_err());
        }
    }
}
