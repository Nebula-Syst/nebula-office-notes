# Code signing policy

**Status:** the Android app is signed with Nebula Office's own key. The installers are not signed yet. We plan to apply to the SignPath Foundation, which signs open
source projects for free. This page describes how releases are built and who approves them.

## Builds

Releases are built only by GitHub Actions, from a tag of this repository, with
[`release.yml`](.github/workflows/release.yml). Nobody builds or uploads installers by hand. Each release
lists the SHA-256 sums of its files in `SHA256SUMS.txt`.

## Roles

| Role | Members |
|---|---|
| Authors and reviewers | [JoseMaria04](https://github.com/JoseMaria04), [JuanEladio04](https://github.com/JuanEladio04) |
| Approvers of each signing | [JoseMaria04](https://github.com/JoseMaria04) |

Changes from anyone else come in through a pull request that a reviewer approves.

## Privacy

See the [privacy policy](PRIVACY.md).

## Uninstalling

On Windows, from Settings > Apps > Installed apps. Your notes stay on the device unless you delete their
folder, given in the privacy policy.
