use rig_reqwest::ReqwestClient;

/// Android refuses plain HTTP, so a server elsewhere needs a secure address there.
pub const HTTPS_ONLY: bool = cfg!(target_os = "android");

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

#[cfg(not(target_os = "android"))]
pub fn client() -> ReqwestClient {
    ReqwestClient::default()
}

#[cfg(target_os = "android")]
pub fn client() -> ReqwestClient {
    static CLIENT: std::sync::OnceLock<ReqwestClient> = std::sync::OnceLock::new();
    CLIENT
        .get_or_init(|| {
            secure!(reqwest::Client::builder())
                .build()
                .or_else(|error| {
                    eprintln!("chat: {error}");
                    reqwest::Client::builder().https_only(true).build()
                })
                .expect("a client without certificates builds")
                .into()
        })
        .clone()
}

#[cfg(not(target_os = "android"))]
pub fn blocking() -> reqwest::blocking::ClientBuilder {
    reqwest::blocking::Client::builder()
}

#[cfg(target_os = "android")]
pub fn blocking() -> reqwest::blocking::ClientBuilder {
    secure!(reqwest::blocking::Client::builder())
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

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
