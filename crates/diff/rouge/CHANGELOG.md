# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.10.9](https://github.com/jcarver989/diff/compare/clankerdiff-rouge-v0.10.8...clankerdiff-rouge-v0.10.9) - 2026-12-01

### Added

- *(rouge)* add a searchable review base control

### Other

- *(release)* version crates independently

## [0.10.8](https://github.com/jcarver989/diff/compare/clankerdiff-rouge-v0.10.7...clankerdiff-rouge-v0.10.8) - 2026-12-01

### Other

- update Cargo.toml dependencies

## [0.10.7](https://github.com/jcarver989/diff/compare/clankerdiff-rouge-v0.10.6...clankerdiff-rouge-v0.10.7) - 2026-11-30

### Other

- update Cargo.toml dependencies

## [0.10.6](https://github.com/jcarver989/diff/compare/clankerdiff-rouge-v0.10.5...clankerdiff-rouge-v0.10.6) - 2026-11-28

### Other

- update Cargo.toml dependencies

## [0.10.5](https://github.com/jcarver989/diff/compare/clankerdiff-rouge-v0.10.4...clankerdiff-rouge-v0.10.5) - 2026-11-25

### Other

- *(rouge)* migrate view tests to ReviewHarness and remove common::run
- *(core)* split session into submodules and move unit tests to tests/
- *(core)* centralize session command gating and split header expansion
- *(core)* model ReviewSession view state with ActiveView and RestorePlan
- *(core)* model source focus and file presentation explicitly

## [0.10.4](https://github.com/jcarver989/diff/compare/clankerdiff-rouge-v0.10.3...clankerdiff-rouge-v0.10.4) - 2026-11-24

### Other

- update Cargo.toml dependencies

## [0.10.2](https://github.com/jcarver989/diff/compare/clankerdiff-rouge-v0.10.0...clankerdiff-rouge-v0.10.2) - 2026-11-19

### Fixed

- *(rouge)* remeasure wrapped Markdown rows on resize ([#149](https://github.com/jcarver989/diff/pull/149))
- *(rouge)* edit comments in their existing cards ([#148](https://github.com/jcarver989/diff/pull/148))

### Other

- Adopt the Rouge 0.2 design system ([#150](https://github.com/jcarver989/diff/pull/150))
- enable clankerdiff-rouge publishing ([#146](https://github.com/jcarver989/diff/pull/146))
- Migrate Diff to published Rouge crates ([#140](https://github.com/jcarver989/diff/pull/140))

## [0.10.0](https://github.com/jcarver989/diff/compare/clankerdiff-gpui-v0.9.0...clankerdiff-gpui-v0.10.0) - 2026-11-03

### Added

- *(gpui)* [**breaking**] resolve shortcuts against the host OS and stop idle caret blinking ([#134](https://github.com/jcarver989/diff/pull/134))

## [0.9.0](https://github.com/jcarver989/diff/compare/clankerdiff-gpui-v0.8.3...clankerdiff-gpui-v0.9.0) - 2026-11-03

### Other

- *(deps)* [**breaking**] upgrade gpui-pre to 0.3.11 and gpui-base to 0.9.0 ([#133](https://github.com/jcarver989/diff/pull/133))
- [**breaking**] replace highlight and review caches with source-owned syntax ([#131](https://github.com/jcarver989/diff/pull/131))

## [0.8.1](https://github.com/jcarver989/diff/compare/clankerdiff-gpui-v0.8.0...clankerdiff-gpui-v0.8.1) - 2026-10-31

### Added

- browse every repository file and rework the viewer toolbar ([#125](https://github.com/jcarver989/diff/pull/125))

## [0.8.0](https://github.com/jcarver989/diff/compare/clankerdiff-gpui-v0.7.1...clankerdiff-gpui-v0.8.0) - 2026-10-29

### Added

- bound the GPUI diff preview and cap the lspd log ([#123](https://github.com/jcarver989/diff/pull/123))
- drop the gpui patch, add a Waveform indicator, virtualize the sidebar ([#122](https://github.com/jcarver989/diff/pull/122))

### Other

- release ([#119](https://github.com/jcarver989/diff/pull/119))

## [0.7.1](https://github.com/jcarver989/diff/releases/tag/clankerdiff-gpui-v0.7.1) - 2026-10-29

### Added

- publish the GPUI crates to crates.io ([#118](https://github.com/jcarver989/diff/pull/118))
- shared keymap, toolbar and command palette across the TUI and desktop ([#115](https://github.com/jcarver989/diff/pull/115))
- look up definitions outside the diff through language servers ([#112](https://github.com/jcarver989/diff/pull/112))
- symbol navigation with definition cards in desktop and TUI ([#110](https://github.com/jcarver989/diff/pull/110))
- commit picker with previews for paging through branch commits ([#109](https://github.com/jcarver989/diff/pull/109))

### Other

- util/ui/diff crate layout, remote machines and framer-generated config ([#104](https://github.com/jcarver989/diff/pull/104))

## [0.1.0](https://github.com/jcarver989/diff/releases/tag/diff-gpui-v0.1.0) - 2026-08-31

### Added

- *(markdown)* render streaming syntax incrementally
- theme pickers for tui, desktop/web
- Use aborium for syntax highlighting
- add checkboxes for files/directories in filepicker
- rough pass on markdown support
- *(gpui)* Add keyboard shortcuts for nav an better font spacing
- *(diff-gpui)* Add filedrawer , resizeable sidebar, and resizeable

### Other

- *(gpui)* Simplify
- stash wip
- *(gpui)* start to add design system
- update gpui crates
- padding
- align checkboxes to right
- *(gpui)* Tweak fonts
- *(fonts)* Add bundled fonts
- stash wip
- *(gpui)* Enable word wrapping
- *(diff-gpui)* Cleanup pass
- *(diff-gpui)* Initial commit
