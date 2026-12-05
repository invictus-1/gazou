# winget manifests

Manifests for the [Windows Package Manager](https://learn.microsoft.com/windows/package-manager/), so Gazou can be installed with `winget install invictus-1.Gazou`. Listing an app on winget is free.

For each release:

1. Copy the newest version folder and change `PackageVersion`, the download URL and the release notes link to the new version.
2. Put the setup's SHA-256 in `InstallerSha256` (GitHub shows it on the release page next to `Gazou-Setup-x.y.z.exe`, or run `winget hash Gazou-Setup-x.y.z.exe`).
3. Check them with `winget validate winget/x.y.z`, and test with `winget install --manifest winget/x.y.z` (this installs Gazou).
4. Open a pull request to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) adding the folder as `manifests/i/invictus-1/Gazou/x.y.z/`. [wingetcreate](https://github.com/microsoft/winget-create) can do this step: `wingetcreate submit winget/x.y.z`.

Setup takes `--silent` to install or update without a window, and registers a quiet uninstall, which is what winget uses.
