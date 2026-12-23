# Frameflow 视频工作台

Frameflow 是由 Freedy-FA 独立开发的原创视频工作台，采用 Rust 编写，在本机运行。它保存本地素材和任务，在本机分析镜头、生成常用画幅，并导出供人工检查和上传的发布素材包。

## 下载与启动

[下载适用于 Windows、Linux 或 macOS 的预编译包](https://github.com/Freedy-FA/video-workbench/releases/latest)。解压到可写目录，视频分析和渲染需要另行安装带有 `ffprobe` 和 `libx264` 的 FFmpeg。

- Windows x64 用户解压 ZIP 后双击 `video-workbench.exe`。
- Linux x64 和 Apple 芯片 Mac 用户解压对应的 `.tar.gz`，进入解压目录，在终端运行 `./video-workbench`。

保持终端窗口打开，在浏览器访问 <http://127.0.0.1:8787>。任务和文件默认保存在运行目录的 `data` 下。升级前请保留这个目录。包内也包含命令行工具 `frameflow` 和 MCP 服务 `frameflow-mcp`。

## 反馈与贡献

- [提建议或报告问题](https://github.com/Freedy-FA/video-workbench/issues/new/choose)。欢迎分享你在剪辑、选封面或打包时遇到的具体问题，以及希望怎样改进。报告故障时请附上系统版本、复现步骤和去掉个人信息的报错内容。
- 想直接改代码，可以先 Fork 仓库，在新分支上完成修改，运行文末的验证命令，再[提交 Pull Request](https://github.com/Freedy-FA/video-workbench/compare)。请说明改动解决了什么问题、如何验证。

## 当前能力

- Axum 本机服务和中文网页，默认只监听 `127.0.0.1:8787`。
- 导入本地视频，任务、文案、分析结果和渲染文件保存在配置的数据目录。
- 抖音单条公开视频支持短链接、作品网址或完整分享文案。工作台直接从抖音获取公开播放版并导入本机，可在任务里预览或下载。
- Rust 按画面色差、变化面积和连续帧判断镜头边界，生成 JSON、Markdown 和 HTML 报告。FFprobe 读取媒体信息，FFmpeg 解码、采样和提取关键帧。
- FFmpeg 将本地视频渲染为竖屏、方形或横屏版本。
- 在任务内预览视频，按秒定位，从当前帧截取 3:4 和 4:3 封面。两张封面支持独立选图、取景和移除。
- 打包时一起保存文案和话题，导出视频、已选封面、`caption.txt` 和 `manifest.json`，可分别下载。打包后可复制包内文案并打开抖音创作者中心。

当前没有本地多平台解析下载器、换脸/配音/改写模型或平台自动发布功能。发布素材包不会向平台提交视频。仅支持抖音公开作品的链接，其他平台的链接会在本机被拒绝。

## 从源码运行

需要 Rust stable 与 FFmpeg（包含 `ffprobe`）。Windows 还需 Visual Studio Build Tools 的 C++ 桌面开发组件，以提供 MSVC linker。

```powershell
git clone https://github.com/Freedy-FA/video-workbench.git
cd video-workbench
# 如需调整数据目录等选项，可复制 .env.example 为 .env
cargo run
```

然后打开 <http://127.0.0.1:8787>。也可以使用 `cargo run --release` 启动优化版本。

## 从分析到交付

1. 在任务卡上选择「分析镜头」。默认阈值 0.24、最短镜头 0.45 秒。短叠化通过对比连续六帧采样检测。快速运动也可能触发分段，可以调高阈值或增加最短时长。旧报告保留原参数。
2. 打开「制作封面」。可输入时间跳转，前后微调按分析得到的帧率估算，未知时按 30 帧/秒。浏览器无法解码视频时可直接选图。上传 JPG、PNG，每张上限 10 MiB，最长边 6000 像素、总像素 2400 万。与比例一致的图片保留原文件。截帧和裁切导出 1440×1920 或 1920×1440 的 JPEG。
3. 填写标题与简介，话题可用逗号或 # 分隔。选择平台、声明并确认发布授权。点击「保存并生成本地素材包」直接使用表单中的最新文案，缺少封面时可选择继续。
4. 在「核对打包内容」查看本次清单和位置。每次成功打包都会在 `data/packages/<任务 ID>/<版本 ID>/` 留下独立副本，旧版本占用磁盘空间。文案、封面变更或重新渲染成功后需再次打包。旧版清单仍可读取。

网页每 5 秒检查任务更新。未点保存的草稿仅在当前页面保留。不要让多个服务同时使用同一个数据目录。

## Agent interfaces

The `frameflow` CLI and `frameflow-mcp` server connect to the local HTTP service and use the same task store as the web interface. Start Frameflow with `cargo run`, then use the CLI in another terminal:

~~~powershell
cargo run --bin frameflow -- health
cargo run --bin frameflow -- list
cargo run --bin frameflow -- import .\\input.mp4 --rights-confirmed --title "Video title"
cargo run --bin frameflow -- analyze <task-id> --scene-threshold 0.24 --min-shot-seconds 0.45
cargo run --bin frameflow -- covers <task-id> --portrait .\3x4.jpg --landscape .\4x3.jpg
cargo run --bin frameflow -- render <task-id> vertical
cargo run --bin frameflow -- publish <task-id> --platform douyin --rights-confirmed
~~~

The analyze and render commands start background jobs. Use `get <task-id>` to check the task stage and result. Set `FRAMEFLOW_URL` or pass `--server` before the subcommand to connect to another Frameflow server.

Configure an MCP client to start `cargo run --bin frameflow-mcp` with working directory set to this repository. It communicates over newline-delimited JSON-RPC on standard input and output. Set `FRAMEFLOW_URL` in the MCP server environment if Frameflow is listening at a different address. The server exposes `health`, `list_tasks`, `get_task`, `import_video`, `resolve_douyin`, `analyze_video`, `render_video`, and `prepare_publish_package` tools. Local file paths passed to `import_video` must be accessible to the MCP server process.

Both interfaces require explicit rights confirmation before importing or preparing a publishing package. The publish command creates local files for manual upload. It does not publish videos to a platform.

The MCP tool `set_covers` takes a task `id` and one or both of `portrait` and `landscape`. Both clients require JPG/PNG files already cropped to the target ratio. The HTTP endpoint `POST /api/tasks/{id}/covers` accepts multipart fields `3x4` and `4x3`, or `remove-3x4=true` and `remove-4x3=true`. Omitted slots remain unchanged. The publish endpoint also accepts `metadata` containing title, description and tags. Use `expected_updated_at` from the task on metadata, cover or package requests to reject stale writes (HTTP 409).

## 配置

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `VIDEO_WORKBENCH_DATA` | `./data` | 本地媒体、任务、分析、渲染和发布包目录 |
| `FRAMEFLOW_PORT` | `8787` | 本机服务端口，修改后同步调整客户端的 FRAMEFLOW_URL |
| `FFMPEG_COMMAND` | `ffmpeg` | FFmpeg 可执行文件名或绝对路径 |
| `FFPROBE_COMMAND` | `ffprobe` | FFprobe 可执行文件名或绝对路径 |
| `UPLOAD_MAX_MIB` | `2048` | 单次上传上限，范围 1–16384 MiB |

## 验证

```powershell
cargo fmt --check
cargo check
cargo test
node --check web/app.js
node --check web/covers.js
```
