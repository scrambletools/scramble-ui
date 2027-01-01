use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use scramble_tls::{Identity, Trust, connect};

fn kept(dir: &std::path::Path, names: &[&str]) -> Identity {
    let names: Vec<String> = names.iter().map(|&name| name.to_owned()).collect();
    Identity::kept(dir, &names).unwrap()
}

#[test]
fn a_certificate_is_kept_until_a_new_name_comes() {
    let dir = tempfile::tempdir().unwrap();
    let first = kept(dir.path(), &["localhost", "10.0.0.2"]);
    let same = kept(dir.path(), &["localhost"]);
    assert_eq!(same.certificate(), first.certificate());
    let other = kept(dir.path(), &["10.0.0.3"]);
    assert_ne!(other.certificate(), first.certificate());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("names.txt")).unwrap(),
        "localhost\n10.0.0.2\n10.0.0.3\n"
    );
}

#[test]
fn a_page_is_served() {
    let dir = tempfile::tempdir().unwrap();
    let identity = kept(dir.path(), &["localhost"]);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let certificate = identity.certificate().to_vec();
    let served = std::thread::spawn(move || {
        for _ in 0..2 {
            let mut stream = identity.accept(listener.accept().unwrap().0).unwrap();
            let mut asked = [0; 3];
            stream.read_exact(&mut asked).unwrap();
            stream.write_all(&vec![asked[0]; 300_000]).unwrap();
            stream.close().unwrap();
        }
    });
    for letter in *b"ab" {
        let socket = TcpStream::connect(address).unwrap();
        let mut stream = connect("localhost", socket, Trust::Anyone).unwrap();
        assert_eq!(stream.certificate().unwrap().as_ref(), Some(&certificate));
        stream.write_all(&[letter; 3]).unwrap();
        stream.flush().unwrap();
        let mut page = Vec::new();
        stream.read_to_end(&mut page).unwrap();
        assert!(page == vec![letter; 300_000], "{} bytes", page.len());
    }
    served.join().unwrap();
}

/// By the system's curl, which doesn't use Secure Transport on a Mac.
#[cfg(not(target_os = "ios"))]
#[test]
fn curl_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    let identity = kept(dir.path(), &["localhost"]);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("https://{}/", listener.local_addr().unwrap());
    let served = std::thread::spawn(move || {
        let mut stream = identity.accept(listener.accept().unwrap().0).unwrap();
        let _ = stream.read(&mut [0; 4096]).unwrap();
        let head = "HTTP/1.1 200 OK\r\ncontent-length: 4\r\nconnection: close\r\n\r\nread";
        stream.write_all(head.as_bytes()).unwrap();
        stream.close().unwrap();
    });
    let curl = std::process::Command::new("curl")
        .args(["-sSk", &address])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&curl.stdout),
        "read",
        "{}",
        String::from_utf8_lossy(&curl.stderr)
    );
    served.join().unwrap();
}
