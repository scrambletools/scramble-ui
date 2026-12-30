# Updates a real MSIX, zip and all-users MSI copy with the real updater, from a local https server.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$failed = 0; $work = 'C:\updates'; $served = "$work\served"; $log = "$work\log.txt"
New-Item -ItemType Directory $work, $served -Force | Out-Null
$kit = (Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\10.*\x64\makeappx.exe' | Select-Object -Last 1).DirectoryName
$openssl = (Get-Command openssl).Source; "openssl: $(& $openssl version)"

function New-Signer($subject) {
  $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $subject -CertStoreLocation Cert:\CurrentUser\My
  $cert | Export-Certificate -FilePath "$work\signer.cer" | Out-Null
  Import-Certificate "$work\signer.cer" -CertStoreLocation Cert:\LocalMachine\Root | Out-Null
  Import-Certificate "$work\signer.cer" -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
  $cert.Thumbprint
}
$ours = New-Signer 'CN=Scramble Tools LLC'
$theirs = New-Signer 'CN=Somebody Else'
function Sign($file, $thumb) { & "$kit\signtool.exe" sign /q /fd SHA256 /sha1 $thumb $file }

$tls = New-SelfSignedCertificate -DnsName localhost -CertStoreLocation Cert:\CurrentUser\My -KeyExportPolicy Exportable
$tls | Export-Certificate -FilePath "$work\tls.cer" | Out-Null
Import-Certificate "$work\tls.cer" -CertStoreLocation Cert:\LocalMachine\Root | Out-Null
$secret = ConvertTo-SecureString 'test' -AsPlainText -Force
$tls | Export-PfxCertificate -FilePath "$work\tls.pfx" -Password $secret | Out-Null
& $openssl pkcs12 -in "$work\tls.pfx" -nodes -passin pass:test -out "$work\tls.pem"
@"
import http.server, ssl, functools
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); context.load_cert_chain(r'$work\tls.pem')
handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=r'$served')
server = http.server.ThreadingHTTPServer(('127.0.0.1', 8443), handler)
server.socket = context.wrap_socket(server.socket, server_side=True); server.serve_forever()
"@ | Set-Content "$work\serve.py"
Start-Process python "$work\serve.py" -WindowStyle Hidden

$env:UPDATE_KEY = python scripts/update-manifest.py keygen "$work\key.pem"
$env:UPDATE_REPO = 'https://localhost:8443'; $env:UPDATE_LOG = $log
foreach ($version in '1.0', '1.1') {
  $env:UPDATE_VERSION = $version
  cargo build -q -p scramble-update --example own_window
  Copy-Item target\debug\examples\own_window.exe "$work\viib-app-$version.exe"
  Sign "$work\viib-app-$version.exe" $ours
}

function New-Msix($version, $publisher, $thumb, $out) {
  $tree = "$work\msix"; Remove-Item -Recurse -Force $tree -ErrorAction Ignore; New-Item -ItemType Directory $tree | Out-Null
  Copy-Item "$work\viib-app-$version.exe" "$tree\viib-app.exe"
  Add-Type -AssemblyName System.Drawing; (New-Object Drawing.Bitmap 150, 150).Save("$tree\logo.png")
  @"
<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10" xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10" xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities" IgnorableNamespaces="uap rescap">
<Identity Name="ScrambleTools.viib" Publisher="$publisher" Version="$version.0.0" ProcessorArchitecture="x64" />
<Properties><DisplayName>viib</DisplayName><PublisherDisplayName>Test</PublisherDisplayName><Logo>logo.png</Logo></Properties>
<Dependencies><TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.17763.0" MaxVersionTested="10.0.26100.0" /></Dependencies>
<Resources><Resource Language="en-us" /></Resources>
<Applications><Application Id="App" Executable="viib-app.exe" EntryPoint="Windows.FullTrustApplication">
<uap:VisualElements DisplayName="viib" Description="Test" BackgroundColor="transparent" Square150x150Logo="logo.png" Square44x44Logo="logo.png" />
</Application></Applications><Capabilities><rescap:Capability Name="runFullTrust" /></Capabilities></Package>
"@ | Set-Content -Encoding utf8 "$tree\AppxManifest.xml"
  & "$kit\makeappx.exe" pack /o /d $tree /p $out | Select-Object -Last 1
  Sign $out $thumb
}
function Publish($target, $file) {
  python scripts/update-manifest.py write --app viib --version 1.1 --tag 1.1 --notes https://viib.run/news --key "$work\key.pem" $served "$target=$file"
}
function Wait-Log($pattern, $what) {
  foreach ($second in 1..90) {
    if ((Test-Path $log) -and (Select-String -Quiet -Path $log -Pattern $pattern)) { Get-Content $log; Remove-Item $log; "passed: $what"; return }
    Start-Sleep 1
  }
  Get-Content $log -ErrorAction Ignore
  Get-ChildItem "$env:LOCALAPPDATA\Packages\ScrambleTools.viib_*\LocalState\update", "$env:TEMP\viib-update" -Recurse -File -ErrorAction Ignore | ForEach-Object { "-- $_"; if ($_.Extension -in '.log', '.json') { Get-Content $_ } }
  "failed: $what"; $script:failed += 1; Remove-Item $log -ErrorAction Ignore
}
$open = { Start-Process explorer.exe "shell:AppsFolder\$((Get-AppxPackage ScrambleTools.viib).PackageFamilyName)!App" }

'== MSIX from a website, whose update is signed by somebody else'
New-Msix '1.0' 'CN=Scramble Tools LLC' $ours "$work\old.msix"
Add-AppxPackage "$work\old.msix"
New-Msix '1.1' 'CN=Somebody Else' $theirs "$served\viib-1.1.msix"
Publish windows-x86_64-msix viib-1.1.msix
& $open; Wait-Log "1.0: not updated: The release isn't signed" 'refused, and the old version opened again'

'== MSIX from a website'
New-Msix '1.1' 'CN=Scramble Tools LLC' $ours "$served\viib-1.1.msix"
Publish windows-x86_64-msix viib-1.1.msix
Start-Sleep 3
& $open; Wait-Log '1.1: updated to 1.1' 'updated and opened again'
$version = (Get-AppxPackage ScrambleTools.viib).Version; if ($version -ne '1.1.0.0') { throw "installed: $version" }
Get-AppxPackage ScrambleTools.viib | Remove-AppxPackage

'== zip with its program in bin'
New-Item -ItemType Directory "$work\zip\viib\bin", "$work\mine\bin" -Force | Out-Null
Copy-Item "$work\viib-app-1.1.exe" "$work\zip\viib\bin\viib-app.exe"; Set-Content "$work\zip\viib\new.txt" 'new'
Copy-Item "$work\viib-app-1.0.exe" "$work\mine\bin\viib-app.exe"
Compress-Archive "$work\zip\viib" "$served\viib-1.1.zip"
Publish windows-x86_64-zip viib-1.1.zip
Start-Process "$work\mine\bin\viib-app.exe"; Wait-Log '1.1: updated to 1.1' 'updated and opened again'
if (-not (Test-Path "$work\mine\new.txt")) { throw 'the zip left out a file' }

'== MSI for all users'
$wix = "$env:USERPROFILE\.dotnet\tools\wix.exe"
if (-not (Test-Path $wix)) { dotnet tool install --global wix --version 5.0.2 }
foreach ($version in '1.0', '1.1') {
  @"
<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Package Name="viib" Manufacturer="Test" Version="$version.0" UpgradeCode="5e0f6f0e-6f0c-4c0c-8a3c-5b2f6f1b8a11">
<MajorUpgrade DowngradeErrorMessage="older" /><MediaTemplate EmbedCab="yes" /><StandardDirectory Id="ProgramFiles64Folder"><Directory Id="APP" Name="viib"><Directory Id="BIN" Name="bin">
<Component><File Name="viib-app.exe" Source="$work\viib-app-$version.exe" /></Component></Directory></Directory></StandardDirectory></Package></Wix>
"@ | Set-Content "$work\viib.wxs"
  & $wix build -arch x64 "$work\viib.wxs" -o "$work\viib-$version.msi"; Sign "$work\viib-$version.msi" $ours
}
Copy-Item "$work\viib-1.1.msi" $served; Publish windows-x86_64-msi viib-1.1.msi
Start-Process msiexec -Wait -ArgumentList '/i', "$work\viib-1.0.msi", '/qn'
Start-Process "$env:ProgramFiles\viib\bin\viib-app.exe"; Wait-Log '1.1: updated to 1.1' 'updated and opened again'

"== winget's own record of an MSIX it installed"
winget --version
winget install --id Microsoft.WindowsTerminal.Preview --source winget --accept-source-agreements --accept-package-agreements --disable-interactivity
Get-AppxPackage Microsoft.WindowsTerminalPreview | Select-Object Name, Version, SignatureKind
$env:WINGET = 'Microsoft.WindowsTerminal.Preview'
cargo test -q -p scramble-update winget_knows -- --ignored
'passed: winget lists it'
if ($failed) { throw "$failed failed" }
