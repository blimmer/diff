# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.10.10](https://github.com/jcarver989/diff/compare/clankerdiff-server-v0.10.9...clankerdiff-server-v0.10.10) - 2026-12-03

### Other

- updated the following local packages: clankerdiff-watch

## [0.10.9](https://github.com/jcarver989/diff/compare/clankerdiff-server-v0.10.8...clankerdiff-server-v0.10.9) - 2026-12-01

### Added

- *(protocol)* support shared review bases in live sessions

### Other

- *(release)* version crates independently

## [0.9.0](https://github.com/jcarver989/diff/compare/clankerdiff-server-v0.8.3...clankerdiff-server-v0.9.0) - 2026-11-03

### Other

- [**breaking**] replace highlight and review caches with source-owned syntax ([#131](https://github.com/jcarver989/diff/pull/131))

## [0.8.2](https://github.com/jcarver989/diff/compare/clankerdiff-server-v0.8.1...clankerdiff-server-v0.8.2) - 2026-10-31

### Added

- serve a diff over stdio and reach a remote's diff server ([#127](https://github.com/jcarver989/diff/pull/127))

## [0.8.1](https://github.com/jcarver989/diff/compare/clankerdiff-server-v0.8.0...clankerdiff-server-v0.8.1) - 2026-10-31

### Added

- browse every repository file and rework the viewer toolbar ([#125](https://github.com/jcarver989/diff/pull/125))

## [0.7.0](https://github.com/jcarver989/diff/compare/clankerdiff-server-v0.6.0...clankerdiff-server-v0.7.0) - 2026-10-29

### Added

- shared keymap, toolbar and command palette across the TUI and desktop ([#115](https://github.com/jcarver989/diff/pull/115))

## [0.6.0](https://github.com/jcarver989/diff/compare/clankerdiff-server-v0.5.0...clankerdiff-server-v0.6.0) - 2026-10-28

### Added

- look up definitions outside the diff through language servers ([#112](https://github.com/jcarver989/diff/pull/112))

## [0.4.0](https://github.com/jcarver989/diff/compare/clankerdiff-server-v0.3.3...clankerdiff-server-v0.4.0) - 2026-10-26

### Other

- util/ui/diff crate layout, remote machines and framer-generated config ([#104](https://github.com/jcarver989/diff/pull/104))

## [0.3.2](https://github.com/jcarver989/diff/compare/clankerdiff-server-v0.3.1...clankerdiff-server-v0.3.2) - 2026-09-20

### Added

- *(diff-ratatui)* Add apply_client_state ([#74](https://github.com/jcarver989/diff/pull/74))

### Other

- *(deps)* bump tokio-tungstenite from 0.28.0 to 0.29.0 ([#68](https://github.com/jcarver989/diff/pull/68))

## [0.3.1](https://github.com/jcarver989/diff/compare/clankerdiff-server-v0.3.0...clankerdiff-server-v0.3.1) - 2026-09-20

### Added

- Add transport trait ([#72](https://github.com/jcarver989/diff/pull/72))
- add message transport APIs ([#70](https://github.com/jcarver989/diff/pull/70))

## [0.3.0](https://github.com/jcarver989/diff/compare/clankerdiff-server-v0.2.1...clankerdiff-server-v0.3.0) - 2026-09-18

### Added

- Remote diff support  ([#64](https://github.com/jcarver989/diff/pull/64))
