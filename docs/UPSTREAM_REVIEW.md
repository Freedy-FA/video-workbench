# 上游源码与许可证审查

本文记录实现 Frameflow 时审阅的指定 GitHub 项目和本机已存在的解析项目。结论用于说明学习来源和代码边界，不表示 Frameflow 获得了任何上游服务授权，也不构成法律意见。仓库快照和上游许可可能变化；分发前应重新核对对应仓库的当前许可证及第三方依赖。

## 视频分析与发布项目

| 项目 | 审阅结论 | 本项目的使用边界 |
| --- | --- | --- |
| [video-analyse](https://github.com/ta867070117/video-analyse) | 仓库提供远程解析 API 文档，没有可用解析源码或标准开源许可证。README 将接口限于学习交流、禁止商业用途，并要求下载内容在 24 小时内删除。 | 原远程适配器已移除。 |
| [rea-video](https://github.com/JuneYaooo/rea-video) | Apache-2.0。项目提供较完整的视频拆解流水线，带来“媒体信息、镜头、关键帧、报告”的工作流参考。 | 不调用其 CLI，不引入其 Python 依赖或源码。Frameflow 使用 Rust 与 FFprobe/FFmpeg 独立实现精简的本地媒体分析。 |
| [MatrixMedia](https://github.com/hanliang97/MatrixMedia) | GPL-2.0-only。发布实现依赖桌面浏览器会话及平台页面自动化；仅替换 HTTP 地址不能移除这部分运行依赖。 | 不调用 MatrixMedia 服务，不复制其自动化代码。Frameflow 目前只生成供用户检查和手动上传的发布素材包。 |

## 本机解析项目

以下项目按审阅时的本地源码快照记录。

| 本机仓库 | 许可证/状态 | 审阅结论与边界 |
| --- | --- | --- |
| `sanmiaohub__video_spider/video_spider-main` | Apache-2.0 | Go 多平台解析实现，可用于理解平台覆盖与模块拆分。源码快照含硬编码登录态数据；Frameflow 不读取、复制、提交或复用其中任何凭据、Cookie 或账号状态。 |
| `ucmao__media-parser/media-parser-main` | MIT | Python/Flask 多平台解析服务，包含 API、Cookie、签名和管理组件，整体范围远大于本项目需要。Frameflow 不引入其源码、服务或登录态。 |
| `smalls0098__video-parse-tools/video-parse-tools-master` | MIT；README 标注项目已停止更新 | 旧版多平台解析实现可用于了解历史接口变化；Frameflow 不复制其实现，也不把旧平台支持宣称为自身能力。 |
| `Tuteri__douyidou-java/douyidou-java-master` | MIT | Java 解析服务参考；Frameflow 不引入其服务端实现，也不把其托管 API 当作本项目的本地解析能力。 |

审阅这些本地项目的目的，是判断是否存在适合精简重写的模块边界和运行依赖。它们的许可证允许何种再利用，应按各自许可证及完整依赖单独判断；本项目没有从这些项目复制实现代码或凭据。

## Frameflow 的实现边界

- 本地任务、上传、FFprobe/FFmpeg 分析、关键帧报告、画幅渲染和发布素材包由本项目 Rust 模块实现。
- rea-video 与 MatrixMedia 不是运行时依赖；构建或启动 Frameflow 不要求安装它们。
- 远程解析适配器和配置已删除。抖音公开链接由本机直接处理。
- 当前没有本地的多平台无水印解析下载器，没有换脸、配音或改写模型，也没有平台自动发布器。不要仅根据上游项目的功能推断 Frameflow 已支持这些功能。
- Frameflow 只面向用户拥有或获得授权处理、编辑和分发的内容。不得将镜头分析或元数据生成当作内容许可证明。
