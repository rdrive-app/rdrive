# 部署指南

RDrive 推荐使用 Docker Compose 部署。默认使用 SQLite 与宿主机目录挂载，适合个人或家庭服务器。

## 环境要求

- Docker 与 Docker Compose v2
- 一个可写的数据目录（容器内以 UID/GID `10001` 运行）
- 默认端口 `2778`
- 可选：HTTPS 反向代理（Caddy、Nginx 等）

> 镜像发布在 Docker Hub：[geekfans/rdrive](https://hub.docker.com/r/geekfans/rdrive)。

## Docker Compose 部署

```bash
git clone https://github.com/rdrive-app/rdrive.git
cd rdrive
cp .env.example .env
sudo install -d -o 10001 -g 10001 ./rdrive-data ./rdrive-data/backups
docker compose up -d
```

打开 `http://127.0.0.1:2778`，创建管理员账号。服务端没有开放注册，后续账号与权限都在这个账号下管理。

`docker-compose.yml` 默认启动两个服务：

| 服务 | 作用 |
| --- | --- |
| `rdrive` | Web 界面、HTTP API、媒体预览、实时事件（SSE） |
| `rdrive-worker` | 周期清理、备份等后台维护任务 |

两个服务共用同一个数据目录：宿主机 `./rdrive-data` 挂载到容器 `/data`，备份目录挂载到容器 `/data/backups`。可通过 `.env` 中的 `RDRIVE_HOST_DATA_DIR` 改为其他路径（例如 `/srv/rdrive/data`）；备份目录默认位于 `<RDRIVE_HOST_DATA_DIR>/backups`，设置 `RDRIVE_HOST_BACKUP_DIR` 可改为其他宿主机目录。通过 `RDRIVE_VERSION` 固定镜像版本，默认使用 `latest`。

### 固定版本与升级

准备升级到 v0.5.0 时，先备份数据库和文件，再在 Compose 项目根目录的 `.env` 中设置 `RDRIVE_VERSION=0.5.0`（不带 `v`）。保留原有数据和备份目录配置，执行：

```bash
docker compose pull && docker compose up -d
docker compose ps
curl -fsS http://127.0.0.1:2778/api/v1/health
```

如果修改了 `RDRIVE_PORT`，请替换最后一行的端口。确认返回的 `status` 为 `ok`、`version` 为 `0.5.0`。若仍是旧版，检查当前 shell 是否设置了覆盖 `.env` 的 `RDRIVE_VERSION`。

### 常用维护命令

```bash
docker compose ps
docker compose logs -f
docker compose pull && docker compose up -d
docker compose down
```

> `docker compose down` 不会删除宿主机目录。升级前建议在 Web 端先做一次备份。

## HTTPS 与反向代理

生产环境建议在前面加一层 HTTPS 反向代理，并设置：

```dotenv
RDRIVE_COOKIE_SECURE=true
RDRIVE_PUBLIC_BASE_URL=https://drive.example.com
```

`RDRIVE_PUBLIC_BASE_URL` 用于图床短链和外部访问地址；如果留空，服务端会根据请求的 Host 推导。

反向代理需要满足：

- 转发 `/api/`、`/i/`、`/s/` 与页面静态资源。
- 放宽请求体上限，覆盖分片大小（默认分片 4 MiB、最大分片 32 MiB）、媒体上传和图床上传限制。
- 透传 `Range` 请求与 `206 Partial Content` 响应，保证视频拖动和断点下载。
- 图床短链 `/i/` 直接转发并保留 `Content-Type`、`ETag`、`Cache-Control` 等缓存头。
- 为登录、分享解锁与上传接口在代理层配置适当的速率限制。
- 不要对外暴露 `.env`、SQLite 数据库、对象目录或备份目录。

Caddy 示例：

```text
drive.example.com {
    reverse_proxy 127.0.0.1:2778
}
```

Nginx 的关键配置通常包括 `client_max_body_size`、`proxy_request_buffering off`，以及保留 `Range` / `Host` / `X-Forwarded-*` 头。

## 数据目录与迁移

| 路径 | 说明 |
| --- | --- |
| `RDRIVE_DATA_DIR` / 容器 `/data` | 数据根目录（宿主机 `RDRIVE_HOST_DATA_DIR`） |
| `rdrive.db` | SQLite 数据库 |
| `objects/` | 本地存储的对象文件 |
| `backups/` | 本地备份目录（宿主机默认 `<RDRIVE_HOST_DATA_DIR>/backups`，可设 `RDRIVE_HOST_BACKUP_DIR`） |

升级或迁移时复制整个数据目录即可，但请先停止服务并确认数据库、对象、备份保持一致。若之前使用过命名的 Docker volume，可先停止两个服务，再将整个 volume 内容复制到空的宿主机目录，确认无误后再启动。

## 媒体工具

Docker 镜像已包含 FFmpeg、`heif-convert`、`cwebp`、`gif2webp`、`tini` 和健康检查工具。原生运行时需要自行安装这些工具，可通过以下环境变量指定可执行文件路径：

| 变量 | 用途 |
| --- | --- |
| `RDRIVE_FFMPEG` | 视频解码 / 封面 / 缩略图，图片缩放 |
| `RDRIVE_FFPROBE` | 媒体探测（时长、编码、分辨率、码率） |
| `RDRIVE_CWEBP` | 生成 WebP 缩略图与图床压缩 |
| `RDRIVE_GIF2WEBP` | 压缩图床中的 GIF 为动态 WebP |
| `RDRIVE_HEIF_CONVERT` | 解码 HEIC / HEIF |
| `RDRIVE_SIPS` | macOS 上的 HEIC 解码备选 |

缺少工具不会阻止普通上传，但相关缩略图、预览或图床压缩会失败或回退。详见 [配置项](/reference/configuration)。

## 从源码运行

需要 Rust 1.89+、Node.js 22+ 与 pnpm 10+：

```bash
cp .env.example .env
cd web && pnpm install && pnpm build && cd ..
cargo run --release --bin rdrive
```

其他服务入口：

```bash
cargo run --bin rdrive-worker
cargo run --bin rdrive-admin -- verify data/rdrive.db
cargo run --bin rdrive-migrate -- preflight --legacy-db old.db
```

## 部署检查清单

- [ ] 数据目录已持久化并正确授权给 UID/GID `10001`
- [ ] 已通过 Web 端创建管理员账号
- [ ] 生产环境已启用 HTTPS，并设置 `RDRIVE_COOKIE_SECURE=true` 与 `RDRIVE_PUBLIC_BASE_URL`
- [ ] 反向代理已放宽上传大小并透传 `Range`
- [ ] 已设置备份目标（本地目录或远程 S3）
- [ ] 如需图床，确认 `cwebp`、`ffmpeg`、`gif2webp` 可用并设置图床公网地址
