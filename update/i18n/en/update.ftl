# The Updates section of an app's Settings. { $app } is the app's name,
# such as prev or plaa, and { $version } a version number such as 2.4.3.
# GitHub, Homebrew, winget, Flatpak and Arch are names; keep them as they are.
update-section = Updates
update-idle = Looks for a newer release on GitHub. Nothing about you or this device is sent.
# Shown instead by an app that is released on its own website.
update-idle-site = Looks for a newer release on the app's website. Nothing about you or this device is sent.
update-check = Check for Updates
update-checking = Checking for updates…
update-up-to-date = { $app } { $version } is the latest version.
update-available = { $app } { $version } is available.
update-installed = { $app } was updated to { $version }.
update-notes = Release Notes
update-install = Update and Restart
# { $percent } is a whole number from 0 to 100.
update-downloading = Downloading { $app } { $version }… { $percent }%
update-restarting = Restarting to install the update…
# Shown under "is available" when installing asks for an administrator's password.
update-password = Installing asks for your password.
# Each of these five is followed by a command on its own line.
update-homebrew = This copy of { $app } came from Homebrew. To update it, run:
update-winget = This copy of { $app } came from winget. The package repository may get the new version a little later. To update it, run:
update-flatpak = This copy of { $app } is a Flatpak. Update it in your software center, or run:
update-arch = This copy of { $app } came from an Arch package. To update it, run:
update-arch-repository = This copy of { $app } came from an Arch package. The package repository may get the new version a little later. To update it, run:
# { $page } is a web address.
update-elsewhere = This copy of { $app } can't update itself. Update it the way you installed it, or get the new version from { $page }
# The tooltip of the button that copies a command.
update-copy = Copy
update-check-failed = Couldn't check for updates.
update-failed = The update wasn't installed.
update-reason-network = GitHub couldn't be reached.
update-reason-network-site = The app's website couldn't be reached.
update-reason-no-manifest = The latest release has no update information that this app can use.
update-reason-unsigned = The release isn't signed by its developer, so it wasn't trusted.
update-reason-damaged = A download didn't match the release, so it was thrown away.
update-reason-canceled = The installation was canceled.
update-reason-refused = The password wasn't accepted, or this account isn't allowed to install software.
update-reason-no-prompt = Nothing on this desktop can ask for your password, so the update couldn't be installed.
update-reason-busy = Another program is installing software. Try again when it's done.
# { $other } is the name of another app, such as triib.
update-reason-conflict = This update can't be installed beside the version of { $other } on this computer. Update { $other } first, then try again.
