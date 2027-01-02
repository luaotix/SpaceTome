# avif-decode 3.0.0

[Upstream library](https://crates.io/crates/avif-decode/3.0.0) by Kornel Lesiński, distributed under [BSD-3-Clause](LICENSE). The upstream archive and checksum are pinned in [source-inputs.json](../../scripts/source-inputs.json).

SpaceTome uses the library sources only. The manifest omits the CLI, PNG encoder and optional assembly so that Windows GNU builds need no NASM. The decoder limits AV1 frame area, checks the color and alpha dimensions before decoding, rejects mismatched decoded color and alpha plane sizes before compositing, and uses two threads. These limits match the clipboard preview budget.
