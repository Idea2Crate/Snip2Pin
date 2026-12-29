# 许可声明来源

`about.toml` 为本地缓存中的 crate 许可和锁定的 winit Git 仓库根许可提供有校验值的 cargo-about 澄清记录。打包前先解析锁定的 Cargo 源，再离线读取缓存源码和仓库内的许可原文。

上游发布包缺少许可文本时，`reviewed.json` 记录人工核对的补充材料。每项绑定版本、发布源码提交和发布时的 `Cargo.toml` 校验值。另有上游原文时还要核对仓库副本的摘要。保留许可和作者元数据，单列标准 SPDX 文本。未经复核的补充材料会阻止打包。

更新依赖先检查新发布包。仍缺许可时，核对新 `.cargo_vcs_info.json` 指向的提交及原文后再更新记录。删除已无引用的条目和副本。

| 仓库副本 | 上游来源 |
| --- | --- |
| `accesskit-LICENSE-APACHE.txt` | [AccessKit/accesskit](https://raw.githubusercontent.com/AccessKit/accesskit/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/LICENSE-APACHE) |
| `accesskit-LICENSE-MIT.txt` | [accesskit](https://raw.githubusercontent.com/AccessKit/accesskit/f3026222559c7f5f46d8f25cb7404de68eb149f0/LICENSE-MIT)、[适配器](https://raw.githubusercontent.com/AccessKit/accesskit/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/LICENSE-MIT) |
| `Apache-2.0.txt` | [google/flatbuffers](https://raw.githubusercontent.com/google/flatbuffers/a2cd1ea3b6d3fee220106b5fed3f7ce8da9eb757/LICENSE) |
| `clipboard-win-LICENSE.txt` | [DoumanAsh/clipboard-win](https://raw.githubusercontent.com/DoumanAsh/clipboard-win/f5c82a7986ab40b61fc11969cdc10a243e73c175/LICENSE) |
| `cookie-factory-LICENSE-MIT.txt` | [rust-bakery/cookie-factory](https://raw.githubusercontent.com/rust-bakery/cookie-factory/d36b805dbd7dd65f2df947235c5bcc573afe2c76/LICENSES/MIT.txt) |
| `egui-LICENSE-MIT.txt` | [emilk/egui](https://raw.githubusercontent.com/emilk/egui/4c9460b644b27168d16fdadf646f4390aab2250f/LICENSE-MIT) |
| `objc2-LICENSE.txt` | [madsmtm/objc2](https://raw.githubusercontent.com/madsmtm/objc2/4fc083f1c6d6784577e38b0ee8dbd344481e2fd2/LICENSE.txt) |
| `PaddleOCR-3.7.0-LICENSE.txt` | [PaddlePaddle/PaddleOCR](https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/v3.7.0/LICENSE) |
| `profiling-LICENSE-MIT.txt` | [aclysma/profiling](https://raw.githubusercontent.com/aclysma/profiling/8271551172eb6fa4cba47369aedd93790c623df9/LICENSE-MIT) |
| `rten-LICENSE-MIT.txt` | [robertknight/rten](https://raw.githubusercontent.com/robertknight/rten/bc1b852cb0ef70a6e8616e884c026f3ce3577c4f/LICENSE-MIT.txt) |
| `rusto-LICENSE.txt` | [byrizki/rusto-rs](https://raw.githubusercontent.com/byrizki/rusto-rs/f1c901d6748c5fb90d2afb06ae78328db89ac0fb/LICENSE) |

Profiling 原文在仓库中只多一个末尾换行。上游 SHA-256 为 `c8167fdeeed46d3f244d3f85c5bf998ce889343691c32be2c61a8bc4b5c08333`，副本校验值见 `reviewed.json`。PaddleOCR 原文随各平台和网页演示的模型分发。

两个 objc2 文件保留上游原文。旧提交使用 `LICENSE.txt`，新提交的 `LICENSE.md` 是含链接的许可声明，未附完整 MIT 文本。复核记录分别绑定对应文件的 SHA-256，不从包作者推断版权人。`dispatch` 在发布提交中仅有清单许可声明。

内嵌字体从注册表包单独收集。保留四份实际字体声明并核对校验值，包括 Hack / Bitstream。按上游字体包的 `egui-icons.txt`，`egui-icons.ttf` 子集沿用 `emoji-icon-font.ttf` 的 MIT 声明。

`NSIS-3.13-COPYING.txt` 保留官方发行包的版权和许可信息，仅归入 Windows 安装器说明。

- 官方归档： <https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip>
- 归档 SHA-256： `ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8`
- 包内文件： `nsis-3.13/COPYING`
- 文件 SHA-256： `388357c1215ff403c5ebde3a5ecd273e68f8b79a579996775245d1ee65442aba`
- 统一为 LF 并清理行尾空白后的 SHA-256： `9afab55b28917f993049218d52d5ed9ec56498bc6d53fe422aea5b60c867ee4b`
