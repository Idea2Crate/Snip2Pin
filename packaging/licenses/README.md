# License collection sources

`about.toml` supplies checksum-bound cargo-about clarifications for license texts
in cached crate sources and for the license at the root of the pinned egui Git
checkout. Packaging resolves the locked Cargo sources, then runs cargo-about
offline. License collection uses cached sources and checked-in license texts.

`reviewed.json` records reviewed fallbacks when a published package omits its
license text. Every entry binds the crate version, published source commit and
the published Cargo.toml checksum. When a separate upstream text exists, the
entry checksums the checked-in copy. Collection preserves license and authors
metadata and labels standard SPDX text separately. An unreviewed fallback fails.

When updating one of these dependencies, check the new package first. For a
package that still omits its license file, verify the text at the new
`.cargo_vcs_info.json` commit before updating the reviewed entry. Remove entries
and copies that are no longer referenced.

| Stored license text | Upstream source |
| --- | --- |
+| `accesskit-LICENSE-APACHE.txt` | [AccessKit/accesskit](https://raw.githubusercontent.com/AccessKit/accesskit/ce8164ba92995cfa86005b6259115e08c8244253/LICENSE-APACHE) |
| `accesskit-LICENSE-MIT.txt` | [AccessKit/accesskit](https://raw.githubusercontent.com/AccessKit/accesskit/ce8164ba92995cfa86005b6259115e08c8244253/LICENSE-MIT) |
| `Apache-2.0.txt` | [google/flatbuffers](https://raw.githubusercontent.com/google/flatbuffers/a2cd1ea3b6d3fee220106b5fed3f7ce8da9eb757/LICENSE), [brendanzab/gl-rs](https://raw.githubusercontent.com/brendanzab/gl-rs/ea503e8d5fb6d73c6030e6191ce738cd3bf3433e/LICENSE) |
| `clipboard-win-LICENSE.txt` | [DoumanAsh/clipboard-win](https://raw.githubusercontent.com/DoumanAsh/clipboard-win/ed27008ae5d1f10cfbb266de039f0fb35fd05a56/LICENSE) |
| `cookie-factory-LICENSE-MIT.txt` | [rust-bakery/cookie-factory](https://raw.githubusercontent.com/rust-bakery/cookie-factory/d36b805dbd7dd65f2df947235c5bcc573afe2c76/LICENSES/MIT.txt) |
| `gbm-sys-LICENSE.txt` | [Drakulix/gbm.rs](https://raw.githubusercontent.com/Drakulix/gbm.rs/2b4047f8e5ab4d050d4ed88f5ee2515069478fac/LICENSE) |
| `libwayshot-xcap-LICENSE.txt` | [nashaofu/wayshot](https://raw.githubusercontent.com/nashaofu/wayshot/4351de93758fa02e3c01b712aabbb8fdb8d7ef19/LICENSE) |
| `objc2-LICENSE.txt` | [madsmtm/objc2](https://raw.githubusercontent.com/madsmtm/objc2/4fc083f1c6d6784577e38b0ee8dbd344481e2fd2/LICENSE.txt) |
| `PaddleOCR-3.7.0-LICENSE.txt` | [PaddlePaddle/PaddleOCR](https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/v3.7.0/LICENSE) |
| `profiling-LICENSE-MIT.txt` | [aclysma/profiling](https://raw.githubusercontent.com/aclysma/profiling/8271551172eb6fa4cba47369aedd93790c623df9/LICENSE-MIT) |
| `rten-LICENSE-MIT.txt` | [robertknight/rten](https://raw.githubusercontent.com/robertknight/rten/bc1b852cb0ef70a6e8616e884c026f3ce3577c4f/LICENSE-MIT.txt) |
| `rusto-LICENSE.txt` | [byrizki/rusto-rs](https://raw.githubusercontent.com/byrizki/rusto-rs/f1c901d6748c5fb90d2afb06ae78328db89ac0fb/LICENSE) |

The Profiling text has one added final newline. Upstream SHA-256 is
`c8167fdeeed46d3f244d3f85c5bf998ce889343691c32be2c61a8bc4b5c08333`. The stored checksum
is recorded in `reviewed.json`. The PaddleOCR text accompanies the model in
the Windows and Linux packages and the web demo.

The two objc2 files are verbatim upstream sources: `LICENSE.txt` from older
published objc2 commits and `LICENSE.md` from newer ones. The latter is an
upstream licensing statement with links, rather than a full MIT license. Each
reviewed entry binds the appropriate statement's SHA-256; no copyright holder is
inferred from package authors. `dispatch` and `drm-fourcc` provide a manifest
license declaration but no separate full license file at their published commits.

Six egui 0.37 crates reference published source commit
`7c0b40402271e8d40cda69f87cf3c2617c2e4382`, which is not retrievable from the
upstream repository. Their reviewed entries retain the verbatim MIT license
from the [official 0.37.0 release source](https://github.com/emilk/egui/blob/841a328ba2dd8f6996beb7189ebb7fc00e668a2a/LICENSE-MIT).
The published Rust and shader files match that release. Entries bind each
published manifest, version and original VCS metadata, so a later dependency
version cannot silently reuse this fallback.

The embedded fonts are collected separately from their registry package. All
four actual font notice files are retained, including the Hack/Bitstream text,
and checksummed so a license change requires review.
The `egui-icons.ttf` subset in egui 0.37 uses the same retained MIT notice as
`emoji-icon-font.ttf`, as documented in the upstream font package's `egui-icons.txt`.

`NSIS-3.13-COPYING.txt` is the official distribution's copyright and license
information, included under a Windows-installer-only heading. Its provenance is:

- Archive: <https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip>
- Archive SHA-256: `ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8`
- Member: `nsis-3.13/COPYING`
- Member SHA-256: `388357c1215ff403c5ebde3a5ecd273e68f8b79a579996775245d1ee65442aba`
- Stored SHA-256 after LF and trailing-whitespace normalization: `9afab55b28917f993049218d52d5ed9ec56498bc6d53fe422aea5b60c867ee4b`
