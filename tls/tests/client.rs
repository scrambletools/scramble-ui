use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use rustls::pki_types::PrivatePkcs8KeyDer;
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use scramble_tls::{Trust, connect};

type Served = StreamOwned<ServerConnection, TcpStream>;

/// Another maker's server, which `talk` speaks for, and its certificate.
fn server(days: i64, talk: fn(Served)) -> (TcpStream, Vec<u8>, JoinHandle<()>) {
    let mut params =
        rcgen::CertificateParams::new(["localhost".into(), "127.0.0.1".into()]).unwrap();
    let now = time::OffsetDateTime::now_utc();
    params.not_before = now - time::Duration::days(3);
    params.not_after = now + time::Duration::days(days);
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = params.self_signed(&key).unwrap().der().clone();
    let authority = cert.to_vec();
    let config = ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![cert],
        PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
    )
    .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let served = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        let connection = ServerConnection::new(Arc::new(config)).unwrap();
        talk(StreamOwned::new(connection, socket));
    });
    (socket, authority, served)
}

/// Sends back what comes, until nothing does.
fn echo(mut stream: Served) {
    let mut buffer = [0; 4096];
    while let Ok(size @ 1..) = stream.read(&mut buffer) {
        stream.write_all(&buffer[..size]).unwrap();
        stream.flush().unwrap();
    }
}

fn attempt(name: &str, days: i64, trust: fn(&[Vec<u8>]) -> Trust<'_>) -> std::io::Result<()> {
    let (socket, authority, served) = server(days, echo);
    let connected = connect(name, socket, trust(&[authority])).and_then(|mut stream| {
        stream.write_all(b"hello")?;
        stream.flush()?;
        let mut answer = [0; 5];
        stream.read_exact(&mut answer)?;
        assert_eq!(&answer, b"hello");
        stream.close()
    });
    served.join().unwrap();
    connected
}

#[test]
fn only_a_trusted_certificate_for_the_name_will_do() {
    attempt("localhost", 30, |own| Trust::Only(own)).unwrap();
    attempt("127.0.0.1", 30, |own| Trust::Only(own)).unwrap();
    attempt("another.example", 30, |_| Trust::Anyone).unwrap();
    assert!(attempt("another.example", 30, |own| Trust::Only(own)).is_err());
    assert!(attempt("localhost", 30, |_| Trust::Only(&[])).is_err());
    assert!(attempt("localhost", 30, |_| Trust::System).is_err());
    assert!(attempt("localhost", -1, |own| Trust::Only(own)).is_err());
}

/// Connects to a server that shows `shown`, and signs with `key`.
fn shows(
    shown: &[Vec<u8>],
    key: &rcgen::KeyPair,
    trust: Trust<'_>,
) -> std::io::Result<Option<Vec<u8>>> {
    #[derive(Debug)]
    struct Shows(Arc<rustls::sign::CertifiedKey>);
    impl rustls::server::ResolvesServerCert for Shows {
        fn resolve(
            &self,
            _: rustls::server::ClientHello<'_>,
        ) -> Option<Arc<rustls::sign::CertifiedKey>> {
            Some(self.0.clone())
        }
    }
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let key = PrivatePkcs8KeyDer::from(key.serialize_der()).into();
    let signer = provider.key_provider.load_private_key(key).unwrap();
    let shown = shown.iter().map(|one| one.clone().into()).collect();
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(Shows(Arc::new(rustls::sign::CertifiedKey::new(
            shown, signer,
        )))));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let served = std::thread::spawn(move || {
        let connection = ServerConnection::new(Arc::new(config)).unwrap();
        echo(StreamOwned::new(connection, listener.accept().unwrap().0));
    });
    let seen = connect("paired", socket, trust).and_then(|stream| stream.certificate());
    served.join().unwrap();
    seen
}

#[test]
fn a_paired_server_is_known_by_its_certificate() {
    let make = || {
        let made = rcgen::generate_simple_self_signed(["paired".to_owned()]).unwrap();
        (made.cert.der().to_vec(), made.signing_key)
    };
    let (own, own_key) = make();
    let (other, other_key) = make();
    let own_alone = [own.clone()];
    let both = [other.clone(), own.clone()];

    for trust in [Trust::Anyone, Trust::Exactly(&own)] {
        assert_eq!(
            shows(&own_alone, &own_key, trust).unwrap().as_ref(),
            Some(&own)
        );
        let borrowed = shows(&own_alone, &other_key, trust);
        assert!(borrowed.is_err(), "a certificate without its key will do");
    }
    assert_eq!(
        shows(&both, &other_key, Trust::Anyone).unwrap(),
        Some(other.clone())
    );
    for shown in [&[other][..], &both] {
        let error = shows(shown, &other_key, Trust::Exactly(&own)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    }
    assert!(shows(&own_alone, &own_key, Trust::Exactly(&[])).is_err());
}

#[test]
fn a_server_that_says_nothing_is_given_up() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    assert!(connect("localhost", socket, Trust::Anyone).is_err());
}

#[test]
fn much_goes_both_ways_without_blocking() {
    const SIZE: usize = 3_000_000;
    let (socket, _, served) = server(30, |mut stream| {
        std::thread::sleep(Duration::from_millis(300));
        let mut all = vec![0; SIZE];
        stream.read_exact(&mut all).unwrap();
        stream.write_all(&all).unwrap();
        stream.conn.send_close_notify();
        stream.flush().unwrap();
    });
    let mut stream = connect("localhost", socket, Trust::Anyone).unwrap();
    stream.socket().set_nonblocking(true).unwrap();
    let sent: Vec<u8> = (0..SIZE).map(|at| (at * 7 / 5) as u8).collect();
    let mut blocked = 0;
    let mut wait = |error: std::io::Error| {
        assert_eq!(error.kind(), ErrorKind::WouldBlock);
        blocked += 1;
        std::thread::sleep(Duration::from_millis(1));
    };
    let mut at = 0;
    while at < SIZE {
        match stream.write(&sent[at..]) {
            Ok(size) => at += size,
            Err(error) => wait(error),
        }
    }
    while let Err(error) = stream.flush() {
        wait(error);
    }
    let mut came = Vec::new();
    let mut buffer = [0; 5000];
    while came.len() < SIZE {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(size) => came.extend_from_slice(&buffer[..size]),
            Err(error) => wait(error),
        }
    }
    assert!(blocked > 0);
    assert!(came == sent, "{} of {SIZE} bytes came", came.len());
    served.join().unwrap();
}

#[test]
fn a_waiting_reader_leaves_the_writer_alone() {
    let (socket, _, served) = server(30, echo);
    let stream = connect("localhost", socket, Trust::Anyone).unwrap();
    let (mut reader, mut writer) = stream.split().unwrap();
    let reading = std::thread::spawn(move || {
        let mut came = vec![0; 100_000];
        reader.read_exact(&mut came).unwrap();
        came
    });
    std::thread::sleep(Duration::from_millis(200));
    let began = std::time::Instant::now();
    let sent: Vec<u8> = (0..100_000).map(|at| (at / 3) as u8).collect();
    for part in sent.chunks(1000) {
        writer.write_all(part).unwrap();
        writer.flush().unwrap();
    }
    assert!(reading.join().unwrap() == sent);
    assert!(began.elapsed() < Duration::from_secs(2));
    writer.close().unwrap();
    drop(writer);
    served.join().unwrap();
}

#[test]
fn random_numbers_differ() {
    let (mut one, mut two) = ([0; 32], [0; 32]);
    scramble_tls::random(&mut one).unwrap();
    scramble_tls::random(&mut two).unwrap();
    assert_ne!(one, two);
}

#[test]
#[ignore = "needs the network"]
fn servers_on_the_web_answer() {
    for host in ["github.com", "api.anthropic.com", "www.apple.com"] {
        let socket = TcpStream::connect((host, 443)).unwrap();
        connect(host, socket, Trust::System).unwrap_or_else(|error| panic!("{host}: {error}"));
    }
}
