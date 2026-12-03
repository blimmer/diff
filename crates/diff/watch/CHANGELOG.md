# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.10.10](https://github.com/jcarver989/diff/compare/clankerdiff-watch-v0.10.9...clankerdiff-watch-v0.10.10) - 2026-12-03

### Fixed

- *(watch)* keep serving requests after file notifications stop
- *(watch)* preserve file watches across directory churn

## [0.10.9](https://github.com/jcarver989/diff/compare/clankerdiff-watch-v0.10.8...clankerdiff-watch-v0.10.9) - 2026-12-01

### Added

- *(watch)* publish base changes across review targets

### Other

- *(release)* version crates independently

## [0.10.7](https://github.com/jcarver989/diff/compare/clankerdiff-watch-v0.10.6...clankerdiff-watch-v0.10.7) - 2026-11-30

### Fixed

- *(watch)* anchor commit stacks on the session's split point ([#168](https://github.com/jcarver989/diff/pull/168))

## [0.8.1](https://github.com/jcarver989/diff/compare/clankerdiff-watch-v0.8.0...clankerdiff-watch-v0.8.1) - 2026-10-31

### Added

- browse every repository file and rework the viewer toolbar ([#125](https://github.com/jcarver989/diff/pull/125))

## [0.7.0](https://github.com/jcarver989/diff/compare/clankerdiff-watch-v0.6.0...clankerdiff-watch-v0.7.0) - 2026-10-29

### Added

- shared keymap, toolbar and command palette across the TUI and desktop ([#115](https://github.com/jcarver989/diff/pull/115))

## [0.4.0](https://github.com/jcarver989/diff/compare/clankerdiff-watch-v0.3.3...clankerdiff-watch-v0.4.0) - 2026-10-26

### Other

- util/ui/diff crate layout, remote machines and framer-generated config ([#104](https://github.com/jcarver989/diff/pull/104))

## [0.3.0](https://github.com/jcarver989/diff/compare/clankerdiff-watch-v0.2.1...clankerdiff-watch-v0.3.0) - 2026-09-18

### Added

- Remote diff support  ([#64](https://github.com/jcarver989/diff/pull/64))

## [0.1.7](https://github.com/jcarver989/diff/compare/clankerdiff-watch-v0.1.6...clankerdiff-watch-v0.1.7) - 2026-09-10

### Fixed

- watch repository directories reliably ([#34](https://github.com/jcarver989/diff/pull/34))

## [0.1.6](https://github.com/jcarver989/diff/compare/clankerdiff-watch-v0.1.5...clankerdiff-watch-v0.1.6) - 2026-09-10

### Fixed

- retain repository snapshots and defer interactive updates ([#33](https://github.com/jcarver989/diff/pull/33))

## [0.1.1](https://github.com/jcarver989/diff/compare/clankerdiff-watch-v0.1.0...clankerdiff-watch-v0.1.1) - 2026-09-09

### Other

- Crate libs.  ([#17](https://github.com/jcarver989/diff/pull/17))

## [0.1.0](https://github.com/jcarver989/diff/releases/tag/clankerdiff-watch-v0.1.0) - 2026-09-08

### Added

- *(diff-watch)* Add diff-watch crate for fs changes backed by notify lib
- *(diff-watch)* Scaffold new crate and add FileWatcher trait and implementation + fake

### Fixed

- *(diff-gpui)* stop theme picker scroll from reaching background content ([#9](https://github.com/jcarver989/diff/pull/9))

### Other

- rename crates to have clankerdiff prefix
- *(diff-git)* Start to cleanup api a bit
