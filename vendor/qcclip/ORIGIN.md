# QcClip source attribution

SpaceTome uses modified portions of [QcClip](https://github.com/mosheng1/QcClip/tree/dff0f507b13b2c8b505b09362cdbf540e446621c) by mosheng1 and the QcClip contributors, under the [Apache License 2.0](LICENSE). The capture and format adapters below use revision dff0f507b13b2c8b505b09362cdbf540e446621c.

| Upstream | Adapted in apps/space-tome/clip/qc | Changes |
| --- | --- | --- |
| src/domain/capture.rs, src/config/clipboard_formats.rs | capture.rs, formats.rs | Selected Windows types, URL formats, explicit source filenames, local observation time and an optional transient clipboard sequence for aggregate counters. Image identifiers include APNG, ICO and AVIF and use the host decoder registry. |
| src/platform/clipboard.rs, src/services/paste_key.rs | mod.rs | Native format selection, filtering, source-independent names and terminal key preference with SpaceTome's own Windows handles, limits and privacy checks |
| src/platform/clipboard/transient.rs, src/services/capture/hash.rs | transient.rs, hash.rs | Adapted pending filter, stable fingerprints and tests to Rust 2021 and the host queue. Carries the observation time through the existing restore window |

The Windows file list adapter in `crates/platform/clipboard.rs` adapts the upstream file_list_preview to a bounded, borrowed HDROP for multiple local image files. SpaceTome supplies the user interface, storage, IPC and keyboard handling. No GPUI or additional network services are bundled.

## List and preview

The interactions in [QcClip](https://github.com/mosheng1/QcClip#悬停内容预览) informed the list cards, the hover delay and the preview controls. [Ditto](https://github.com/sabrogden/Ditto/blob/master/ReadMe.md#basic-usage) also informed the double-click and Enter gestures. SpaceTome implements these independently with its own Win32 windows, layout, rich-text reader and delivery code.

## Temporary window dismissal

Modified from QcClip by mosheng1 and the QcClip contributors, revision [68163743b7f9a6fbd327d832106668656af0954e](https://github.com/mosheng1/QcClip/tree/68163743b7f9a6fbd327d832106668656af0954e), under the same [Apache License 2.0](LICENSE).

| Upstream | Changes in SpaceTome |
| --- | --- |
| [Physical bounds, outside click policy and tests](https://github.com/mosheng1/QcClip/blob/68163743b7f9a6fbd327d832106668656af0954e/src/windows/main/window_visibility.rs#L1914-L1978), [IME check](https://github.com/mosheng1/QcClip/blob/68163743b7f9a6fbd327d832106668656af0954e/src/platform/window.rs#L1491-L1510) | Adapted in apps/space-tome/popup.rs for the launcher and clipboard. Uses signed Win32 coordinates, native frame and owner hit tests, and each view’s pin, modal and drag state. |
| [Mouse down dispatch](https://github.com/mosheng1/QcClip/blob/68163743b7f9a6fbd327d832106668656af0954e/src/platform/input.rs#L477-L489), [subscription](https://github.com/mosheng1/QcClip/blob/68163743b7f9a6fbd327d832106668656af0954e/src/windows/main/mod.rs#L94-L116), [menu priority](https://github.com/mosheng1/QcClip/blob/68163743b7f9a6fbd327d832106668656af0954e/src/windows/menu/service.rs#L179-L207) | Reuses hooks.rs and the host UI queue. Each reveal gets a generation number. The inline menu consumes its dismissal click. |

The SpaceTome host owns activation, additional foreground notifications and diagnostics. It does not keep temporary windows permanently topmost or restore the previous foreground on outside clicks.
