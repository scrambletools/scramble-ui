# Apple's encryption

An app on the App Store in France needs a French encryption declaration when it carries an industry-standard cipher that isn't the one in Apple's system, and the libraries it links count. An app that only uses the system's needs no document. See Apple's [export compliance documentation](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption/).

On a Mac, an iPhone and an iPad these crates carry no cipher of their own. Nothing has to be turned on, and nothing changes on other systems, which keep rustls.

| Part | On Apple's systems |
| --- | --- |
| `scramble-tls` | Secure Transport and the Security framework |
| `scramble-update` | `scramble-tls` |
| `scramble-control`'s `chat`, and the assistant | reqwest on Secure Transport |
| `scramble-system`'s `secrets` | The keychain |
| scramble-media's `apple/ffmpeg.sh` | FFmpeg and SRT on Secure Transport and CommonCrypto |

What stays is hashes, signatures to verify an update with, and random numbers, which encrypt nothing.

Secure Transport speaks TLS 1.2 at most. A server that takes only 1.3 refuses it.

## `scramble-tls`

```toml
scramble-tls = { git = "https://github.com/scrambletools/scramble-ui", rev = "…", features = ["server", "ureq"] }
```

```rust
let socket = TcpStream::connect_timeout(&address, wait)?;
socket.set_read_timeout(Some(wait))?;
let mut stream = scramble_tls::connect("example.com", socket, Trust::System)?;
```

- `connect` gives a `Stream` to read and write. `Trust::Only` takes an authority of the app's own, as tests do, and `Trust::Anyone` any certificate, as a Chromecast needs.
- An app that pairs with a device connects with `Trust::Anyone` the first time only, reads `stream.certificate()`, has the person compare digits made from it on both sides, and keeps it. From then on `Trust::Exactly` with that certificate refuses every other one before `connect` returns. The server sees no certificate of the client's, so the client has to prove who it is above TLS.
- The handshake is done when `connect` returns. After it, `stream.socket()` takes other timeouts, or `set_nonblocking`. Without blocking, call `flush` until it is `Ok`: what a write left over waits for that.
- `stream.split()` gives a reader and a writer for two threads.
- `Identity::kept` (feature `server`) makes a certificate for the names a page is reached by and keeps it in a folder, and `accept` answers a connection with it. On Apple's systems the files have other names, so a browser asks once more about a certificate made by an older version.
- `scramble_tls::ureq()` (feature `ureq`) goes in `tls_config` of ureq's settings. The app's own ureq needs `default-features = false`, or it brings rustls back.
- `random` fills bytes from the system.
- A connection that is cut off ends as a closed one does on Apple's systems, so the protocol above has to know how long a message is.
- On Android `Trust::System` reads the authorities in `SSL_CERT_FILE`, which `scramble_ui::mobile` sets.

## WebRTC

`str0m` has Apple's encryption as its feature `apple-crypto`. Turn off its default features, and choose by target in Cargo.toml.

## Checking an app

`cargo tree --target aarch64-apple-ios -e normal,build -i aws-lc-rs`, and the same for `ring`, `aes` and `rustls`, should find nothing. Then run scramble-media's `apple/check-encryption.sh` on the finished app. It fails a build with a cipher of its own, wherever it came from.
