# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.10.9](https://github.com/jcarver989/diff/compare/clankerdiff-markdown-v0.10.8...clankerdiff-markdown-v0.10.9) - 2026-12-01

### Other

- *(release)* version crates independently

## [0.10.8](https://github.com/jcarver989/diff/compare/clankerdiff-markdown-v0.10.7...clankerdiff-markdown-v0.10.8) - 2026-12-01

### Other

- update Cargo.toml dependencies

## [0.10.7](https://github.com/jcarver989/diff/compare/clankerdiff-markdown-v0.10.6...clankerdiff-markdown-v0.10.7) - 2026-11-30

### Other

- update Cargo.toml dependencies

## [0.10.6](https://github.com/jcarver989/diff/compare/clankerdiff-markdown-v0.10.5...clankerdiff-markdown-v0.10.6) - 2026-11-28

### Other

- update Cargo.toml dependencies

## [0.10.5](https://github.com/jcarver989/diff/compare/clankerdiff-markdown-v0.10.4...clankerdiff-markdown-v0.10.5) - 2026-11-25

### Other

- update Cargo.toml dependencies

## [0.10.4](https://github.com/jcarver989/diff/compare/clankerdiff-markdown-v0.10.3...clankerdiff-markdown-v0.10.4) - 2026-11-24

### Other

- update Cargo.toml dependencies

## [0.10.2](https://github.com/jcarver989/diff/compare/clankerdiff-markdown-v0.10.1...clankerdiff-markdown-v0.10.2) - 2026-11-19

### Other

- update Cargo.toml dependencies

## [0.10.1](https://github.com/jcarver989/diff/compare/clankerdiff-markdown-v0.10.0...clankerdiff-markdown-v0.10.1) - 2026-11-17

### Other

- Migrate Diff to published Rouge crates ([#140](https://github.com/jcarver989/diff/pull/140))

## [0.9.0](https://github.com/jcarver989/diff/compare/clankerdiff-markdown-v0.8.3...clankerdiff-markdown-v0.9.0) - 2026-11-03

### Other

- [**breaking**] replace highlight and review caches with source-owned syntax ([#131](https://github.com/jcarver989/diff/pull/131))

## [0.6.0](https://github.com/jcarver989/diff/compare/clankerdiff-markdown-v0.5.0...clankerdiff-markdown-v0.6.0) - 2026-10-28

### Added

- look up definitions outside the diff through language servers ([#112](https://github.com/jcarver989/diff/pull/112))

## [0.4.0](https://github.com/jcarver989/diff/compare/clankerdiff-markdown-v0.3.3...clankerdiff-markdown-v0.4.0) - 2026-10-26

### Other

- util/ui/diff crate layout, remote machines and framer-generated config ([#104](https://github.com/jcarver989/diff/pull/104))

## [0.1.2](https://github.com/jcarver989/diff/compare/clankerdiff-markdown-v0.1.1...clankerdiff-markdown-v0.1.2) - 2026-09-10

### Added

- Streaming rendering ([#21](https://github.com/jcarver989/diff/pull/21))

### Added

- Source-buffer and retained-reference-prefix copy counters, plus regression coverage for growing paragraphs, lists, quotes, and nested fences without rescanning completed semantic prefixes.

- Retained semantic stream parsing with settled-block reuse, reference-definition invalidation, incremental open fences, and actual parser/scan work counters.
- `MarkdownStream::source_revision()` distinguishes source changes from completion and empty resumption. Source revisions advance on nonempty pushes and replacements; stream revisions retain their existing lifecycle semantics.

## [0.1.1](https://github.com/jcarver989/diff/compare/clankerdiff-markdown-v0.1.0...clankerdiff-markdown-v0.1.1) - 2026-09-09

### Other

- Crate libs.  ([#17](https://github.com/jcarver989/diff/pull/17))

## [0.1.0](https://github.com/jcarver989/diff/releases/tag/diff-markdown-v0.1.0) - 2026-08-31

### Added

- *(markdown)* render streaming syntax incrementally

### Other

- add markdown crate
- shuffle files around and break up crates
