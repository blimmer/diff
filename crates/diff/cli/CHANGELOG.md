# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.10.10](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.10.9...clankerdiff-cli-v0.10.10) - 2026-12-03

### Other

- updated the following local packages: clankerdiff-server

## [0.10.9](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.10.8...clankerdiff-cli-v0.10.9) - 2026-12-01

### Added

- *(cli)* accept an initial review base on startup

### Other

- *(release)* version crates independently

## [0.10.8](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.10.7...clankerdiff-cli-v0.10.8) - 2026-12-01

### Other

- update Cargo.lock dependencies

## [0.10.7](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.10.6...clankerdiff-cli-v0.10.7) - 2026-11-30

### Other

- update Cargo.lock dependencies

## [0.10.6](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.10.5...clankerdiff-cli-v0.10.6) - 2026-11-28

### Other

- update Cargo.lock dependencies

## [0.10.5](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.10.0...clankerdiff-cli-v0.10.5) - 2026-11-25

### Other

- Migrate Diff to published Rouge crates ([#140](https://github.com/jcarver989/diff/pull/140))

## [0.9.0](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.8.3...clankerdiff-cli-v0.9.0) - 2026-11-03

### Other

- update Cargo.lock dependencies

## [0.8.2](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.8.1...clankerdiff-cli-v0.8.2) - 2026-10-31

### Added

- serve a diff over stdio and reach a remote's diff server ([#127](https://github.com/jcarver989/diff/pull/127))

## [0.8.0](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.7.1...clankerdiff-cli-v0.8.0) - 2026-10-29

### Added

- bound the GPUI diff preview and cap the lspd log ([#123](https://github.com/jcarver989/diff/pull/123))

## [0.7.0](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.6.0...clankerdiff-cli-v0.7.0) - 2026-10-29

### Added

- shared keymap, toolbar and command palette across the TUI and desktop ([#115](https://github.com/jcarver989/diff/pull/115))

## [0.6.0](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.5.0...clankerdiff-cli-v0.6.0) - 2026-10-28

### Added

- look up definitions outside the diff through language servers ([#112](https://github.com/jcarver989/diff/pull/112))
- symbol navigation with definition cards in desktop and TUI ([#110](https://github.com/jcarver989/diff/pull/110))

## [0.5.0](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.4.0...clankerdiff-cli-v0.5.0) - 2026-10-27

### Added

- commit picker with previews for paging through branch commits ([#109](https://github.com/jcarver989/diff/pull/109))

## [0.4.0](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.3.3...clankerdiff-cli-v0.4.0) - 2026-10-26

### Other

- util/ui/diff crate layout, remote machines and framer-generated config ([#104](https://github.com/jcarver989/diff/pull/104))

## [0.3.3](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.3.2...clankerdiff-cli-v0.3.3) - 2026-09-30

### Other

- update Cargo.lock dependencies

## [0.3.2](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.3.1...clankerdiff-cli-v0.3.2) - 2026-09-20

### Other

- update Cargo.lock dependencies

## [0.3.0](https://github.com/jcarver989/diff/compare/clankerdiff-cli-v0.2.1...clankerdiff-cli-v0.3.0) - 2026-09-18

### Added

- Remote diff support  ([#64](https://github.com/jcarver989/diff/pull/64))
- *(clankerdiff)* Update diff when files change
- theme pickers for tui, desktop/web
- Use aborium for syntax highlighting
- add checkboxes for files/directories in filepicker
- rough pass on markdown support
- prototype tui ipc
- *(cli)* basic cli

### Fixed

- relax versions for unpublished local crates ([#54](https://github.com/jcarver989/diff/pull/54))
- retain repository snapshots and defer interactive updates ([#33](https://github.com/jcarver989/diff/pull/33))

### Other

- release ([#59](https://github.com/jcarver989/diff/pull/59))
- release ([#55](https://github.com/jcarver989/diff/pull/55))
- release ([#52](https://github.com/jcarver989/diff/pull/52))
- release ([#50](https://github.com/jcarver989/diff/pull/50))
- release ([#40](https://github.com/jcarver989/diff/pull/40))
- release ([#37](https://github.com/jcarver989/diff/pull/37))
- release ([#35](https://github.com/jcarver989/diff/pull/35))
- release ([#31](https://github.com/jcarver989/diff/pull/31))
- release ([#29](https://github.com/jcarver989/diff/pull/29))
- release ([#24](https://github.com/jcarver989/diff/pull/24))
- release ([#22](https://github.com/jcarver989/diff/pull/22))
- release ([#20](https://github.com/jcarver989/diff/pull/20))
- release ([#18](https://github.com/jcarver989/diff/pull/18))
- Crate libs.  ([#17](https://github.com/jcarver989/diff/pull/17))
- The desktop, web and TUI uis don't expose a clear way to switch the git diff mode ([#14](https://github.com/jcarver989/diff/pull/14))
- rename crates to have clankerdiff prefix
- release
- simplify
- stash wip
- update cli to use new crates
- use domain socekts for ipc
- remove web support from cli as it doesn't make sense

## [0.1.0](https://github.com/jcarver989/diff/releases/tag/clankerdiff-v0.1.0) - 2026-08-31

### Added

- theme pickers for tui, desktop/web
- Use aborium for syntax highlighting
- add checkboxes for files/directories in filepicker
- rough pass on markdown support
- prototype tui ipc
- *(cli)* basic cli

### Other

- simplify
- stash wip
- update cli to use new crates
- use domain socekts for ipc
- remove web support from cli as it doesn't make sense
