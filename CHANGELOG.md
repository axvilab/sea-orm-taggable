# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project adheres to
[Semantic Versioning](https://semver.org/).

## [0.1.2] - 2026-12-01

### Changed

- Crate metadata: the homepage points to the crate's page on axvi.dev.

## [0.1.1] - 2026-12-01

### Changed

- Docs: the README and crate description describe the crate on its own, without comparisons
  to other frameworks.

## [0.1.0] - 2026-11-30

### Added

- `tag` and `taggable` entities and their migration (`schema`): slugs unique per type,
  tag positions, cascade from tags to the pivot.
- `Taggable` and `HasTags::tags()`: `get`, `of_type`, `query`, `attach`, `detach`,
  `detach_all`, `sync`, `sync_type`, `sync_ids`, `has`.
- Tags from names, matched ignoring case or by slug: `find_or_create`, `find_from_string`,
  `find_many_from_string`, `find_from_string_of_any_type`, `containing`, `with_type`,
  `ordered`, `types`.
- Tag ordering: `set_new_order`, `move_to_start`, `move_to_end`, `move_order_up`,
  `move_order_down`, `swap_order_with`.
- `TagFilters`: `with_any_tags`, `with_all_tags`, `without_tags`,
  `with_any_tags_of_any_type`, `with_all_tags_of_any_type`, `with_any_tags_of_type`,
  `untagged`.
- `load_tags`, `count_tags`, `delete_orphans`; `tag::Model::tagged`.

[0.1.2]: https://github.com/axvilab/sea-orm-taggable/releases/tag/v0.1.2
[0.1.1]: https://github.com/axvilab/sea-orm-taggable/releases/tag/v0.1.1
[0.1.0]: https://github.com/axvilab/sea-orm-taggable/releases/tag/v0.1.0
