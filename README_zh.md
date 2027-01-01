<p align="center">
  <img src="docs/assets/logo.png" alt="RDrive" width="112">
</p>

<h1 align="center">RDrive</h1>

<p align="center">
  <a href="README.md">English</a> · <strong>简体中文</strong>
</p>

<p align="center">
  面向个人与家庭的自托管文件中心、媒体工作台和同步服务。
</p>

<p align="center">
  <a href="https://github.com/rdrive-app/rdrive/actions/workflows/ci.yml"><img src="https://github.com/rdrive-app/rdrive/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/rdrive-app/rdrive/releases"><img src="https://img.shields.io/github/v/release/rdrive-app/rdrive?display_name=tag&sort=semver" alt="Release"></a>
  <a href="https://hub.docker.com/r/geekfans/rdrive"><img src="https://img.shields.io/docker/pulls/geekfans/rdrive" alt="Docker Pulls"></a>
  <a href="https://github.com/rdrive-app/rdrive-app"><img src="https://img.shields.io/badge/App-Android-3DDC84?logo=android&logoColor=white" alt="RDrive App"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-blue" alt="License"></a>
</p>

RDrive 使用 Rust、Axum、SQLite 与 React 构建。服务端负责文件、媒体、分享、存储与增量同步，移动端专注于相册自动备份和媒体管理。

> 移动端项目：[rdrive-app/rdrive-app](https://github.com/rdrive-app/rdrive-app)

## 核心能力

| 模块 | 能力 |
| --- | --- |
| 文件空间 | 目录、分片与断点上传、下载、配额、回收站、收藏、最近访问、搜索、历史版本与 ZIP 下载 |
| 媒体中心 | 图片、视频、音乐、Live Photo、EXIF/GPS、地图聚类、RAW/连拍分组、那年今日、缩略图和在线播放 |
| 文档预览 | Markdown、CSV、代码高亮、文本编辑、ETag 并发保护与版本记录 |
| 分享与协作 | 短链、密码、有效期、访问与下载限制、相册分享、独立分享管理与失效回收 |
| 私密空间 | 独立密码解锁，与媒体、搜索、分享、回收站及同步数据隔离 |
| 图床 | 可独立开关图床模块，提供短链、访问令牌、PicGo 兼容上传接口以及默认开启的 WebP 压缩开关 |
| 去重与同步 | 全局内容去重、引用保存、设备配对、增量变更、墓碑与离线操作 |
| 存储与备份 | 本地磁盘与单个 S3 兼容后端、在线迁移、完整性校验、定时快照与恢复 |
| 账号与安全 | Argon2id、会话管理、HttpOnly Cookie、Bearer Token、头像与基础安全设置 |

## 使用 Docker Compose

镜像发布在 [Docker Hub](https://hub.docker.com/r/geekfans/rdrive)，Compose 会直接拉取镜像，无需本地安装 Rust 或 Node.js。

```bash
git clone https://github.com/rdrive-app/rdrive.git
cd rdrive
sudo install -d -o 10001 -g 10001 ./rdrive-data ./rdrive-data/backups
docker compose up -d
```

打开 `http://127.0.0.1:2778`，按页面引导初始化管理员账号。

Compose 默认启动两个服务：

- `rdrive`：Web、API、媒体预览与实时事件服务
- `rdrive-worker`：周期清理与维护任务

两个服务都将 Compose 文件旁的宿主机目录 `./rdrive-data` 挂载到容器的 `/data`，并将备份目录挂载到 `/data/backups`。可在 `.env` 中设置 `RDRIVE_HOST_DATA_DIR=/srv/rdrive/data` 指定其他数据目录；备份目录默认位于 `<RDRIVE_HOST_DATA_DIR>/backups`，设置 `RDRIVE_HOST_BACKUP_DIR` 可将备份保存到其他宿主机目录（容器内路径仍为 `/data/backups`）。

```bash
cp .env.example .env
docker compose pull
docker compose up -d
```

常用维护命令：

```bash
docker compose ps
docker compose logs -f
docker compose pull && docker compose up -d
docker compose down
```

从旧命名卷 `rdrive-data` 升级时，先停止两个服务，将卷内全部数据复制到空的宿主机目录，再启动 Compose。确认文件正常后再清理旧卷。`docker compose down` 会保留宿主机目录。

## 下载桌面平台版本

每次推送 `v*` 标签后，发布流水线会同时生成 Docker 镜像和 GitHub Release。可在 [Releases](https://github.com/rdrive-app/rdrive/releases) 下载以下完整运行包：

| 平台 | 发布文件 |
| --- | --- |
| Linux x64 | `rdrive-vX.Y.Z-linux-amd64.tar.gz` |
| macOS Apple Silicon | `rdrive-vX.Y.Z-mac-arm64.tar.gz` |
| Windows x64 | `rdrive-vX.Y.Z-windows-x64.zip` |

每个包都包含 `rdrive`、`rdrive-worker`、`rdrive-migrate`、`rdrive-admin`、`web/dist`、示例环境配置与许可证。解压后进入目录再启动，使 `web/dist` 能被正确找到：

```bash
# Linux
./rdrive

# macOS
./rdrive

# Windows PowerShell
.\rdrive.exe
```

RDrive 会优先读取当前目录的 `.env` 或进程环境变量。原生运行不内置 FFmpeg、HEIC 解码器等外部工具；缺少这些工具不会阻止上传，但无法生成对应缩略图或视频预览。缩略图与预览图在系统存在 `cwebp` 时输出 WebP，否则自动回退为 JPEG。Docker 镜像已包含 FFmpeg、`heif-convert`、`cwebp`（`webp` 包）、`tini` 与健康检查所需工具。

图床默认将新上传的图片压缩为 WebP（最长边不超过 2560 px），并且只保存压缩后的文件。图床设置中的开关只影响之后的上传：关闭后新图片按原样保存，已有图片不会被改写。图片转换需要 `ffmpeg` 与 `cwebp`，GIF 转换需要 `webp` 包提供的 `gif2webp`。

## 移动端

[RDrive App](https://github.com/rdrive-app/rdrive-app) 是配套的 Flutter 客户端，当前以 Android 为主。它连接同一个 RDrive 服务，主要提供：

- 历史媒体扫描与按目录选择同步范围
- Wi-Fi 环境下自动备份、增量扫描与后台保活指引
- 云端相册、视频、音乐和私密空间预览
- 本地资源与云端内容的双向传输
- 手动上传下载、分享、回收站与设备同步

App 与服务端共用账号、配额、去重规则、媒体元数据和分享接口。

## 配置

核心设置可以直接在 Web 的“设置”页面修改并持久化到 SQLite；环境变量用于首次部署或覆盖运行参数。

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `RDRIVE_VERSION` | `latest` | Compose 使用的 Docker 镜像版本 |
| `RDRIVE_PORT` | `2778` | Compose 映射到宿主机的端口 |
| `RDRIVE_HOST_DATA_DIR` | `./rdrive-data` | Compose 数据宿主机目录 |
| `RDRIVE_HOST_BACKUP_DIR` | `<RDRIVE_HOST_DATA_DIR>/backups` | Compose 备份宿主机目录 |
| `RDRIVE_BIND` | `127.0.0.1:2778` | 服务监听地址；容器内固定为 `0.0.0.0:2778` |
| `RDRIVE_DATA_DIR` | `data` | 数据库、对象和派生资源的数据根目录 |
| `RDRIVE_WEB_DIR` | `web/dist` | 前端静态资源目录 |
| `RDRIVE_STORAGE_BACKEND` | `local` | 初始存储后端：`local` 或 `s3` |
| `RDRIVE_BACKUP_DIR` | `<data>/backups` | 本地备份包目录 |
| `RDRIVE_PUBLIC_BASE_URL` | 未设置 | 图床短链与外部访问使用的公网地址 |
| `RDRIVE_COOKIE_SECURE` | `false` | HTTPS 部署时设置为 `true` |
| `RDRIVE_MAINTENANCE_INTERVAL_SECONDS` | `3600` | 周期维护间隔 |

完整的本地运行示例见 [`.env.example`](.env.example)。S3 凭据、上传限制、图床开关、站点标题、分享策略、定时备份和会话策略均可在管理界面配置。

容器默认以 UID/GID `10001` 运行。挂载宿主机目录时，需要授予该用户读写权限：

```bash
chown -R 10001:10001 ./rdrive-data
```

## 从源码运行

环境要求：

- Rust 1.89+
- Node.js 22+ 与 pnpm 10+
- 可选：`ffmpeg`、`ffprobe`
- 可选：Linux 使用 `heif-convert`，macOS 可使用系统 `sips`
- 可选：`cwebp`（libwebp），用于生成 WebP 缩略图、预览图与图床压缩；不可用时自动回退 JPEG
- 可选：`gif2webp`（libwebp），用于转换图床中上传的动态 GIF

```bash
cp .env.example .env

cd web
pnpm install
pnpm build
cd ..

cargo run --release --bin rdrive
```

开发模式可以分别启动后端与 Vite：

```bash
cargo run --bin rdrive
cd web && pnpm dev
```

其他服务入口：

```bash
cargo run --bin rdrive-worker
cargo run --bin rdrive-admin -- verify data/rdrive.db
cargo run --bin rdrive-migrate -- preflight --legacy-db old.db
```

## 存储与备份

RDrive 支持本地磁盘和单个 S3 兼容后端。切换后端不会自动搬移旧对象，需要在“设置 → 存储运维”中执行复制、校验和原子切换。

“设置 → 备份与恢复”支持本地目录与独立远程 S3 两种目标。备份包包含一致性 SQLite 快照、原件、头像和带 SHA-256 的清单；恢复先写入全新目录，避免覆盖在线数据库。完整恢复命令可通过 `rdrive-admin` 查看。

## 安全部署

- 公网访问应使用 HTTPS 反向代理，并设置 `RDRIVE_COOKIE_SECURE=true` 与 `RDRIVE_PUBLIC_BASE_URL`。
- 反向代理请求体上限应覆盖分片、图床和媒体上传限制。
- 正确转发 `Range` 请求和 `206` 响应，避免视频拖动与断点续传失效。
- 图床短链 `/i/` 需要直接转发并保留 `Content-Type`、`ETag` 与缓存头。
- 在反向代理或网关层为登录、分享解锁和上传接口配置速率限制。
- 不要暴露 `.env`、SQLite 数据库、对象目录或备份文件。

## API 与项目结构

HTTP 接口基路径为 `/api/v1`，健康检查为 `GET /api/v1/health`。浏览器使用 HttpOnly Cookie，原生客户端和第三方工具使用 `Authorization: Bearer`。接口定义见 [docs/openapi.yaml](docs/openapi.yaml)。

```text
.
├── src/                       # HTTP 服务与三个运维入口
├── crates/
│   ├── rdrive-domain/         # 领域实体与规则
│   ├── rdrive-application/    # 用例、端口与业务编排
│   ├── rdrive-infra/          # SQLite、存储与备份适配器
│   ├── rdrive-http/           # Axum 路由、认证与流式响应
│   ├── rdrive-jobs/           # 后台维护任务
│   └── rdrive-migration/      # 旧库预检与迁移
├── migrations/                # SQLite schema
├── tests/                     # 集成与 HTTP 测试
├── web/                       # React 管理界面
├── scripts/                   # 发布与维护脚本
├── Dockerfile
└── docker-compose.yml
```

## 开发与发布

提交前运行：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cd web && pnpm check:i18n && pnpm build
```

## 贡献与许可

欢迎通过 Issue 和 Pull Request 参与改进。提交功能时请同时补充测试，并保持 API、OpenAPI 定义与前端行为一致。

项目采用 [AGPL-3.0](LICENSE) 许可证。
