# Changelog

Versions follow [Semantic Versioning](https://semver.org/). This project is in initial development. Release notes follow [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- A standalone Windows and Linux app for the bundled MRI practice cases. Closing its window stops the local viewer.

## [0.1.0-alpha.2] - 2026-12-02

### Changed

- Ship the LupaFrame Education License with each package. Educational use is free and commercial use requires a paid agreement.
- Put direct downloads for Apple silicon, Windows, Ubuntu, Fedora, and Arch at the top of every release.

## [0.1.0-alpha.1] - 2026-12-02

### Added

- Apple silicon preview with a bundled runtime for preparing scans offline.
- Portable Windows browser viewer and Linux tar, Ubuntu DEB, Fedora RPM, and Arch packages for x86-64 and ARM64.
- Shared appointment matching and contour review in both macOS viewers. Each approved finding links to its source slice in all three MRI planes.
- Separate review and bookmarks for multiple findings, plus independent vertebral numbering review for single-level lumbar cases.

### Changed

- Native and browser STL export use craft-mesh. The facet geometry and millimetre scale stay the same.

### Fixed

- A mismatched chart, missing or changed contour decision, or withdrawn approval holds native 3D and clears the previous finding.
- A contour tied to contrast T1 stays with that series when the same study's T2 is opened.
- Swapped or missing targets and uncertain vertebral numbering hold the affected native view.

[Unreleased]: https://github.com/bnelabs/LupaFrame/compare/v0.1.0-alpha.2...main
[0.1.0-alpha.2]: https://github.com/bnelabs/LupaFrame/releases/tag/v0.1.0-alpha.2
[0.1.0-alpha.1]: https://github.com/bnelabs/LupaFrame/releases/tag/v0.1.0-alpha.1
