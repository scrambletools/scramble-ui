#!/bin/bash
# links.sh DEVICE APP SAID: a link of the web opens the sample, as its site says so
set -x
device=$1 app=$2 said=$3
site=sample.scramble.test
work=$(mktemp -d)
echo "127.0.0.1 $site" | sudo tee -a /etc/hosts
openssl req -x509 -newkey rsa:2048 -nodes -days 90 -keyout "$work/key.pem" -out "$work/cert.pem" -subj "/CN=$site" \
    -addext "subjectAltName=DNS:$site" -addext "basicConstraints=critical,CA:TRUE" -addext "extendedKeyUsage=serverAuth" -addext "keyUsage=critical,digitalSignature,keyCertSign"
cat >"$work/serve.py" <<'PY'
import http.server, json, ssl, sys
body = json.dumps({"applinks": {"details": [{"appIDs": ["SAMPLE.tools.scramble.sample"], "components": [{"/": "/*"}]}]}}).encode()
class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
server = http.server.ThreadingHTTPServer(("127.0.0.1", 443), Site)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(sys.argv[1], sys.argv[2])
server.socket = context.wrap_socket(server.socket, server_side=True)
server.serve_forever()
PY
sudo python3 "$work/serve.py" "$work/cert.pem" "$work/key.pem" >"$work/served" 2>&1 &
sleep 3
curl -sS --cacert "$work/cert.pem" "https://$site/.well-known/apple-app-site-association"; echo
xcrun simctl keychain "$device" add-root-cert "$work/cert.pem"
xcrun simctl spawn "$device" swcutil developer-mode -e true
xcrun simctl uninstall "$device" tools.scramble.sample
xcrun simctl install "$device" "$app"
sleep 10
xcrun simctl spawn "$device" swcutil show 2>&1 | grep -i -B3 -A12 "scramble" | head -60
said="$(xcrun simctl get_app_container "$device" tools.scramble.sample data)/Documents/said.txt"
for turn in cold running; do
    xcrun simctl openurl "$device" "https://$site/call?$turn"
    sleep 15
    grep "^started\|link" "$said" | sed "s/^/link $turn: /"
done
xcrun simctl io "$device" screenshot "$4/links.png"
cat "$work/served"
