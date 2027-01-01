# Updates

The apps built on scramble-ui (prev, plaa, triib, dreem and foon) can
update themselves from their GitHub releases when the user asks. The
check, the signed manifest, the download, the install for each kind of
install and all the text are the `scramble-update` crate, in `update/`,
which doesn't need iced. scramble-ui's `update` feature passes it on and
adds the row in Settings that shows it all. An app with a window of its
own, such as viib, uses the crate alone;
`update/examples/own_window.rs` shows all of it.

## What the user sees

Settings has a Check for Updates button in the General tab. After a
check, the row says one of these:

- The app is up to date.
- A newer version is out, with a link to its release notes and an
  Update and Restart button. While the file downloads, the row shows
  its progress.
- A newer version is out, but this install updates another way, with the
  command or steps for it. How this copy was installed decides, not
  which tools the computer has: a copy that a package repository or
  Homebrew keeps track of shows that tool's command, and any other
  updates itself.
- The check or the update failed, and why. A failed update leaves the
  installed version as it was, and the app starts again.

Only production builds have the row. A dev build would otherwise
install the release over itself. The app can also dim Update and
Restart and say why, as foon does during a call, and add a line about
what the update restarts, as triib does for the AVB entities.

For pictures of the row, such as a website's, `Updater::example` shows
a newer version as a given kind of install would find it, whether that
install updates itself or gets a notice. It is shown in any build, and
its buttons do nothing.

A copy from the Microsoft Store or the Mac App Store has no row, and
never checks, as the store updates it.

Nothing goes online until the user clicks. A later "Check
automatically" switch would start off. Each app's privacy statement
names the check.

The row's text comes from scramble-ui, translated once into the 38
languages the apps share, in `update/i18n/LANG/update.ftl`. The app tells it
the language in use. Text that only one app needs, such as triib's AVB
line or its Arch steps, comes from that app.

## Releases

Each release carries `update.json` and `update.json.sig`. The manifest
has the app's name, its version, its tag and a list of targets. A
target names a system, a processor and a kind of install, such as
`linux-x86_64-deb-ubuntu24.04` or `macos-aarch64-pkg`, and lists the
files to install, each with its size and SHA-256. Most targets have one
file. plaa's .deb and .rpm targets also list the avb-endpointd and gptpd
packages from the same release, since they have no repository. A target
always lists every helper the app can use, and the updater leaves out
the ones a computer has no use for.

An Arch package's target is `linux-x86_64-pacman`, `linux-aarch64-pacman`
or `linux-riscv64-pacman`, with a `.pkg.tar.zst` or `.pkg.tar.xz` and no
flavor. A file name can't contain a colon, which every version of the
updater refuses along with the whole manifest, so these packages can't
have an epoch. Updaters from before a kind of target was added ignore it.

A version is `1.2.3`, or `1.2` for the same as `1.2.0`. The row shows it
as the manifest writes it.

An app that isn't released on GitHub gives an https address in place of
its repository, for a folder that holds `update.json`, its signature and
the files it lists. Files have to stay there under their own names, with
the version in them, for as long as the manifest lists them. Each system
can have a folder and a manifest of its own. The manifest's `notes` is
then the page for the Release Notes button, which isn't shown without
one, and the row's text says the app's website instead of GitHub.

A copy that can't update itself names the page to download from: the
latest release on GitHub, or the website's home page. An app with its
own window can give another with `Notice::text_with_page`.

An app's Android package can be listed as `android-aarch64-apk`, or with
`arm`, `x86_64` or `x86`, or the list can have no files at all, with the
script's `--no-files`. Either way the updater only tells of the new
version, as Android installs apps itself.

The signature is Ed25519 over the manifest, in hex, made by
`scripts/update-manifest.py` with the app's own update key. Each app
has its own key, so a key leaked from one repository can't sign
another app's updates. The private key is the `UPDATE_SIGNING_KEY`
secret: in the `release` environment for plaa, beside the Mac signing
secrets, and in the app's own repository for the others. The owner
keeps an offline copy. The app has the public key built in.

The release job writes the manifest from the files it uploads, after
any renaming (plaa's release.yml turns `~` into `.`), the same files
SHA256SUMS lists. Releases are drafted and published by hand. The
manifest is signed when the draft is made, so a draft's files must not
be swapped afterwards. dreem builds in its private repository and
uploads to scrambletools/dreem-releases; that is the repository its
updates come from. Workflows fetch the script from scramble-ui at the
pinned commit.

## Without encryption

The check and the downloads use https, whose encryption is in rustls and
aws-lc-rs, except on Apple's systems, where it is Apple's own
(ENCRYPTION.md). An app that must not have any turns off the `net` feature of
`scramble-update` and downloads with the system's own https instead:

1. Get the two files at `manifest_addresses`, and give their contents to
   `read`, which answers as `check` does.
2. Save each file of `downloads` at the path it names, and call `start`,
   which refuses any that isn't what the manifest lists.

What is left is Ed25519 to verify the signature (ed25519-dalek and
curve25519-dalek) and SHA-2 to hash the files (sha2). Neither encrypts
or decrypts anything. `crypto-common`, which they bring, has only
definitions.

scramble-ui's `update` feature always has `net`. A build that only a store
updates, such as one for the Mac App Store, takes `update-by-store` instead.
It has the same calls, so the app's code stays as it is, but the row is never
shown, `check` finds nothing newer and no code for https is built in. Cargo
only adds features, so the app's Cargo.toml asks for `update-by-store`, and a
feature of its own, left out of the store's build, adds `update`:

```toml
[features]
default = ["updates"]
updates = ["scramble-ui/update"]
```

## How it works

1. Check: two requests, with no token and nothing about the user, for
   `https://github.com/OWNER/REPO/releases/latest/download/update.json`
   and its signature, or for the same two files at the app's own
   address. GitHub's "latest" leaves out drafts and
   prereleases. The app refuses a manifest that is unsigned or wrongly
   signed, made for another app, or not newer than the running
   version.
2. Kind of install, found at the check, since it may ask the package
   tools:
   - Windows: the MSI's folder, under `%LOCALAPPDATA%\Programs`, or
     under Program Files for dreem's, which installs for everyone. Or
     else a folder unpacked from the zip, when the user can write it.
     The program is at the top of the folder, or in `bin` as dreem's is.
     A zip can be unpacked in Program Files too, so there the registry
     has to list the MSI.
   - Windows, in an MSIX package: Windows says where the package came
     from. The Store's gets no row, and one its developer signed updates
     itself, unless winget lists it as `ScrambleTools.APP` among the
     packages it installed. Any other origin gets the notice.
   - macOS: the App Store if the bundle has its receipt. Homebrew if brew installed this copy. brew moves an app into
     place and leaves a link to it in `Caskroom/APP/VERSION`, so the link
     has to lead to the running app. A `.pkg` leaves no link, so there
     it is the copy in /Applications while the cask is installed.
     Otherwise a `.pkg` install for the apps that ship one (plaa and
     triib, with the receipts run.plaa and run.triib), or an app bundle
     for the apps that ship a disk image (prev and foon).
   - Linux: Flatpak when `FLATPAK_ID` is set, an AppImage when
     `APPIMAGE` is set. Otherwise the owner of the binary, asked of
     `dpkg -S`, `rpm -qf` or `pacman -Qqo`, decides: a .deb, an .rpm or
     an Arch package. A binary that no package owns came from a
     tarball; its prefix is the folder above its `bin`.
   - An Arch package is a repository's when `pacman -Si` finds its name
     and `pacman -Qi` says it was validated, by a signature or a
     checksum. "Validated By: None" is a package file installed by hand
     or by makepkg, also when a repository has one of the same name.
   - A .deb or .rpm's flavor comes from the installed package's version:
     `dpkg-query -W -f '${Version}'` gives `0.7.1-1~ubuntu24.04` and
     `rpm -q --qf '%{RELEASE}'` gives `1.fc44`. A package without a suffix,
     like prev's, has the plain target. When no target matches, after a
     distribution upgrade for instance, the row shows the notice instead
     of guessing from os-release.
3. Download: the target's files go to a fresh folder only the user can
   write, `~/.cache/APP/update` on Linux and the user's own temporary
   folder elsewhere, or the package's own data folder for an MSIX, as
   Windows redirects the rest, through ureq on a background thread. A file whose
   size or hash doesn't match the manifest stops the update.
4. Install: the app saves its state and quits. A helper, the app's
   binary started with an update flag, waits for it to exit, checks the
   manifest's signature and the files' hashes again, installs as the
   table below says, then starts the app again. On Windows and macOS
   the helper runs from a copy, outside an MSIX's package too, so nothing it replaces is in use; an
   AppImage runs it from the AppImage file; elsewhere every install
   replaces files by renaming, so the helper runs in place. The app can
   give its own way to start (foon goes through D-Bus, and in the
   background if it ran there) and its own step after the install
   (triib restarts the avb-endpointd@ user services). If the install
   fails or is canceled, the helper still starts the app, which shows
   what went wrong.

| Kind | Install |
|---|---|
| Windows MSI | Check that Windows finds the MSI signed by Scramble Tools LLC, then run it with `/passive`. Each has a fixed upgrade code, so the old version is replaced. All but dreem's are per-user, with no password; Windows asks for an administrator's for dreem's. |
| Windows zip | Replace the files in the app's folder. |
| MSIX from a website | Check the signature as for the MSI, then `Add-AppxPackage` with the app's running copies closed, and open the app again. No password. The new package needs the same name and publisher, or Windows would add it beside the old one. |
| MSIX from winget | Notice: `winget upgrade --id ScrambleTools.APP`. |
| Microsoft Store, Mac App Store | Nothing is shown. |
| macOS app bundle (prev, foon) | Mount the disk image and check the new bundle: its Developer ID must be Scramble Tools LLC with the app's team ID, and Apple must have notarized it. A file the app downloads has no quarantine flag, so Gatekeeper wouldn't check it. Then swap the bundle in with a rename, which keeps foon's login item and its camera and microphone permissions. |
| macOS `.pkg` (plaa, triib) | Check `pkgutil --check-signature`: "Developer ID Installer: Scramble Tools LLC" with the team ID, and "trusted by the Apple notary service". Then open it in Apple's Installer, which asks for the password itself, and wait for Installer to quit; the package's postinstall runs as with a fresh install. The update is done when the app's Info.plist shows the new version, read from `/Applications/APP.app` when that exists and from the copy that ran otherwise, and the app reopens from the same place. |
| Homebrew | Notice: `brew upgrade --cask APP`. |
| AppImage | Replace the file at `APPIMAGE` with a rename. |
| Lone binary | A tarball's binary outside any `bin` folder: replace just that file, for the apps that list it (prev). The others give a notice. |
| Tarball | Replace the running program in `bin/` and the rest of the archive's tree, such as other programs and `share/`, with renames, keeping a desktop entry's full path to the binary. Files the new release dropped stay. Only when the user can write the prefix; otherwise, and for an app that says so, a notice. triib's tarball is unpacked into `/` as root and needs `setcap`, so it always gets the notice with its README's commands. |
| `.deb` or `.rpm` | Install the target's files with one `apt-get install`, or `dnf install` (`zypper` on openSUSE), through `pkexec`, which asks for the password. Both take unsigned local packages. |
| Arch, by hand | The same with `pacman -U --noconfirm`, which keeps pacman's records right. Only for a package of the same name as the installed one; otherwise a notice with the app's own steps. Omarchy's guard on `pacman -Syu` lets it through. |
| Arch, from a repository | Notice: `sudo pacman -Syu`, or `omarchy update` on Omarchy, which blocks the first. It says that the repository may get the version a little later, as the winget notice does. |
| Flatpak | Notice. |

Of the packages in a .deb, .rpm or Arch target, the updater leaves out:

- any that is installed at the same or a newer version, as apt refuses to
  go back, and dnf and pacman do;
- a helper that isn't installed, unless the new version of the app
  requires it, or the installed version of the app's own package carried
  it and the new one doesn't;
- a helper that another installed package provides.

An update never removes another package, such as another of these apps.
When the packages in it conflict with one that stays installed, the
update stops with nothing changed, and the row names the app to update
first. So it does when the update needs a newer helper than the one
another app's package provides. `apt-get -s`, `rpm --test` and
`pacman --print` find this before the password prompt, except for a
conflict on Arch, which pacman only looks for after it. apt-get then
runs with `--no-remove`. The one exception is a package that the app's
own new package replaces, by `Replaces` in a .deb or `Obsoletes` in an
.rpm, such as its own under an old name.

When installing fails, the row says why: the password prompt was
dismissed, the password was refused, nothing on the desktop can ask for
one (`pkexec` without a polkit agent), or another program is installing
software. pacman's lock gets half a minute to clear before the password
prompt. Anything else shows what the tool said.

## Per app

| App | Updates itself | Notice |
|---|---|---|
| prev | MSI, zip, app bundle, AppImage, tarball, lone binary, .deb, .rpm | Homebrew, Arch, Flatpak |
| plaa | MSI, zip, .pkg, .deb and .rpm with avb-endpointd and gptpd | Homebrew, Arch, and a copy outside a package |
| triib | MSI, zip, .pkg, .deb, .rpm | Homebrew, Arch, tarball |
| dreem | MSI, zip, app bundle, tarball (its usr/ tree), .deb, .rpm | Homebrew, Arch, lone binary |
| foon | MSI, app bundle, .deb and .rpm with avb-endpointd and gptpd | Arch, and a copy outside a package |

## Outside the updater

- avb-endpointd and gptpd update with plaa's packages, or with triib's,
  which carry both inside them on a computer with triib. foon checks the
  daemon's features and copes with an older one.
- foon's internet call mailbox is a Cloudflare Worker that maintainers
  deploy. Users update foon when they like, so each deploy has to keep
  working with the oldest foon in use; a protocol version in foon's
  requests would make that easy.
- Each app's privacy text names the check: prev's specs page, plaa.run
  (one block in 37 catalogs), dreem.run, and foon.run.
- dreem restarts itself when its binary changes. Its helper replaces
  the binary only after dreem has quit, so the two don't overlap.

## Open questions

- Whether `spctl` calls a notarized bundle "Notarized Developer ID" on
  every macOS the apps support; to try on the Mac mini.

## Order of work

1. scramble-ui: the `update` feature, with tests for manifests, version
   order and finding the kind of install, and the Settings row.
2. prev: its key, the release step and the row; then a test of each kind
   on Linux here, the Windows mini PC and the Mac mini.
3. plaa, triib, dreem and foon, each in its own session: bump
   scramble-ui, add the key, the release step and the row.

An app's first release with the updater can only be updated by the next
one. Anyone on an older version, such as dreem 0.1.0, updates by hand
once.
