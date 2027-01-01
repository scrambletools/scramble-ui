#!/bin/bash
# Tries a link of the web: links.sh DEVICE APP, on a computer for tests only, whose hosts it changes.
set -euo pipefail

device=$1
app=$2
site=sample.scramble.test
id=tools.scramble.sample
work=$(mktemp -d)
echo "127.0.0.1 $site" | sudo tee -a /etc/hosts >/dev/null

cat >"$work/names" <<END
[req]
distinguished_name = name
x509_extensions = root
prompt = no
[name]
CN = $site
[root]
basicConstraints = critical,CA:TRUE
keyUsage = critical,keyCertSign
[site]
keyUsage = critical,digitalSignature
extendedKeyUsage = serverAuth
subjectAltName = DNS:$site
END
openssl req -x509 -newkey rsa:2048 -nodes -days 30 -config "$work/names" -subj "/CN=Sample root" -keyout "$work/root.key" -out "$work/root.pem" 2>/dev/null
openssl req -new -newkey rsa:2048 -nodes -config "$work/names" -keyout "$work/site.key" -out "$work/site.csr" 2>/dev/null
openssl x509 -req -in "$work/site.csr" -CA "$work/root.pem" -CAkey "$work/root.key" -CAcreateserial -days 30 \
    -extfile "$work/names" -extensions site -out "$work/site.pem" 2>/dev/null
cat >"$work/serve.py" <<'END'
import http.server, json, ssl, sys

links = {"applinks": {"details": [{"appIDs": [sys.argv[3]], "components": [{"/": "/*"}]}]}}

class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = json.dumps(links).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def setup(self):
        self.request = context.wrap_socket(self.request, server_side=True)
        super().setup()

context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(sys.argv[1], sys.argv[2])
http.server.ThreadingHTTPServer(("127.0.0.1", 443), Site).serve_forever()
END
sudo python3 "$work/serve.py" "$work/site.pem" "$work/site.key" "SAMPLE1234.$id" 2>"$work/served" &
trap 'sudo pkill -f "$work/serve.py"' EXIT

xcrun simctl keychain "$device" add-root-cert "$work/root.pem"
xcrun simctl uninstall "$device" "$id"
xcrun simctl install "$device" "$app"
tool=$(xcrun simctl getenv "$device" SIMULATOR_ROOT)/System/Library/PrivateFrameworks/SharedWebCredentials.framework/Support/swcutil
known() { xcrun simctl spawn "$device" "$tool" show | grep -A4 "$id" || true; }
for _ in $(seq 40); do
    ! known | grep -q "Approval: *approved" || break
    sleep 5
done
said=$(xcrun simctl get_app_container "$device" "$id" data)/Documents/said.txt
for turn in first second; do
    xcrun simctl openurl "$device" "https://$site/call?$turn"
    for _ in $(seq 30); do
        ! grep -qs "^opened link https://$site/call?$turn\$" "$said" || continue 2
        sleep 1
    done
    echo "error: the sample did not hear of the $turn link" >&2
    known >&2
    tail -n 5 "$work/served" "$said" >&2 || true
    exit 1
done
[ "$(grep -c "^started" "$said")" = 1 ]
echo "links of the web: passed, the first one started the sample"
