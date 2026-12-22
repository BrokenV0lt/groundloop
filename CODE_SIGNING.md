# Code signing policy

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

**Status:** not active yet. We plan to apply after the first public release. Until it's approved, downloads aren't signed and Windows may show a warning.

## What gets signed
Only these files, built by this repository's release workflow (`.github/workflows/release.yml`) from the tagged source:
- `Groundloop.exe`, the app
- `Groundloop-Setup-X.Y.Z.exe`, its installer

The installer also carries four open-source plugins made by others (Surge XT, Surge XT Effects, Dexed and Airwindows Consolidated). They are their makers' own unmodified builds, checked against known hashes by `tools/plugins.sh`, and are not signed by this project.

Every signing request is approved by hand. Nothing built outside the workflow is signed.

## Team
| Role | Who |
|---|---|
| Author and committer | [BrokenV0lt](https://github.com/BrokenV0lt) |
| Reviewer | [BrokenV0lt](https://github.com/BrokenV0lt). Changes from anyone else are reviewed before they're merged. |
| Approver | [BrokenV0lt](https://github.com/BrokenV0lt) |

Multi-factor authentication is required on GitHub and SignPath.

## Privacy
See [PRIVACY.md](PRIVACY.md).
