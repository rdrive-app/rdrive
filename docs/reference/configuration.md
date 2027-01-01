# 配置项

RDrive 的配置分三层：

1. **环境变量**：首次部署、进程运行参数、外部工具路径与 Compose 变量。
2. **数据库中的站点 / 图床 / 存储 / 备份设置**：在 Web “设置”页修改，持久化到 SQLite，部分字段会覆盖环境变量的初始值。
3. **请求级参数**：上传冲突策略、分享选项等。

## 环境变量

### 服务与路径

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `RDRIVE_BIND` | `127.0.0.1:2778` | 服务监听地址；Compose 容器内为 `0.0.0.0:2778` |
| `RDRIVE_DATA_DIR` | `./data` | 数据根目录（数据库、对象、衍生文件等） |
| `RDRIVE_DATABASE_PATH` | `<data>/rdrive.db` | SQLite 数据库路径，可覆盖默认位置 |
| `RDRIVE_STORAGE_PATH` | `<data>/objects` | 本地对象目录，可覆盖默认位置 |
| `RDRIVE_WEB_DIR` | `./web/dist` | Web 前端静态资源目录 |
| `RDRIVE_BACKUP_DIR` | `<data>/backups` | 本地备份输出目录 |
| `RDRIVE_PUBLIC_BASE_URL` | 未设置 | 图床短链与外部访问使用的公网地址，未设置时按请求 Host 推导 |
| `RDRIVE_COOKIE_SECURE` | `false` | HTTPS 部署时设为 `true` |
| `RDRIVE_CORS_ORIGIN` | 未设置 | 允许的跨域来源（单个） |
| `RDRIVE_MAINTENANCE_INTERVAL_SECONDS` | `3600` | 周期维护间隔（秒） |
| `RDRIVE_EXTERNAL_MAINTENANCE` | 未设置 | Compose 中主服务设为 `true`，由 `rdrive-worker` 负责周期维护 |

### 上传与配额初始值

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `RDRIVE_DEFAULT_QUOTA_BYTES` | 20 GiB（`21474836480`） | 新账号默认配额 |
| `RDRIVE_DEFAULT_CHUNK_BYTES` | 4 MiB | 默认分片大小 |
| `RDRIVE_MAX_PART_BYTES` | 32 MiB | 单片最大大小 |
| `RDRIVE_MAX_IMAGEBED_BYTES` | 50 MiB | 图床单张上传上限初始值（之后由图床设置覆盖） |
| `RDRIVE_MAX_AVATAR_BYTES` | 5 MiB | 头像上传上限（已从设置页移除，仅保留环境变量） |

> 站点设置中的“媒体上传上限”默认 `0`，表示不限制。

### 存储后端初始值

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `RDRIVE_STORAGE_BACKEND` | `local` | `local` 或 `s3`，仅首次启动生效，之后以存储设置为准 |
| `RDRIVE_S3_ENDPOINT` | — | S3 端点，如 `http://127.0.0.1:9000` |
| `RDRIVE_S3_REGION` | `us-east-1` | 区域 |
| `RDRIVE_S3_BUCKET` | — | 存储桶 |
| `RDRIVE_S3_PREFIX` | 空 | 对象键前缀 |
| `RDRIVE_S3_ACCESS_KEY` | — | 访问密钥 |
| `RDRIVE_S3_SECRET_KEY` | — | 密钥 |

### 外部媒体工具路径

未设置时按名称从 `PATH` 查找。

| 变量 | 工具 | 用途 |
| --- | --- | --- |
| `RDRIVE_FFMPEG` | `ffmpeg` | 视频解码、封面、缩略图、音频封面、图片缩放 |
| `RDRIVE_FFPROBE` | `ffprobe` | 探测时长、编码、分辨率、码率 |
| `RDRIVE_CWEBP` | `cwebp` | 生成 WebP 缩略图 / 预览图 / 图床压缩 |
| `RDRIVE_GIF2WEBP` | `gif2webp` | 图床中 GIF 转动态 WebP |
| `RDRIVE_HEIF_CONVERT` | `heif-convert` | Linux 上解码 HEIC / HEIF |
| `RDRIVE_SIPS` | `sips` | macOS 上解码 HEIC / HEIF 的备选 |

### Docker Compose 变量

`.env.example` 中用于 Compose 插值的变量：

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `RDRIVE_VERSION` | `latest` | 使用的 Docker 镜像标签（`docker.io/geekfans/rdrive`） |
| `RDRIVE_PORT` | `2778` | 映射到宿主机的端口 |
| `RDRIVE_HOST_DATA_DIR` | `./rdrive-data` | 宿主机数据目录，挂载到容器 `/data` |
| `RDRIVE_HOST_BACKUP_DIR` | `<RDRIVE_HOST_DATA_DIR>/backups` | 宿主机备份目录，挂载到容器 `/data/backups` |
| `RDRIVE_BACKUP_DIR` | `/data/backups` | 容器内备份目录，对应宿主机 `RDRIVE_HOST_BACKUP_DIR` |

> Compose 中的 `RDRIVE_DATA_DIR`、`RDRIVE_WEB_DIR`、`RDRIVE_BACKUP_DIR` 等是**容器内路径**；`RDRIVE_HOST_DATA_DIR`、`RDRIVE_HOST_BACKUP_DIR` 与 `RDRIVE_PORT` 是宿主机视角的配置。

## Web 设置页（持久化到 SQLite）

### 站点与上传（`site`）

接口：`GET / PUT /api/v1/admin/settings/site`

| 字段 | 默认 | 说明 |
| --- | --- | --- |
| `title` | `RDrive` | 站点标题，应用到浏览器标题与页面 |
| `default_chunk_size` | 4 MiB | 默认分片大小 |
| `max_part_size` | 32 MiB | 最大分片大小 |
| `max_media_bytes` | `0` | 媒体单个上传上限，`0` 表示无上限 |
| `trash_retention_days` | `7` | 回收站保留天数 |

站点公开信息通过 `GET /api/v1/site` 返回标题等公开字段。

### 账户与安全

- 修改密码：`PUT /api/v1/auth/password`
- 查看会话：`GET /api/v1/auth/sessions`
- 撤销其他会话：`POST /api/v1/auth/sessions/revoke-others`
- 撤销指定会话：`DELETE /api/v1/auth/sessions/{id}`
- 安全事件：`GET /api/v1/auth/security-events`
- 头像：`PUT /api/v1/auth/avatar`、`DELETE /api/v1/auth/avatar`
- 会话有效期由应用配置管理（`session_ttl_hours`，默认 30 天）

### 存储与备份

- 存储设置：`GET / PUT /api/v1/admin/settings/storage`
- 存储维护：`GET /api/v1/admin/maintenance/storage/usage`、`POST .../check`、`POST .../migrate`
- 备份设置：`GET / PUT /api/v1/admin/settings/backup`

备份设置默认值：

| 字段 | 默认 |
| --- | --- |
| `enabled` | `false` |
| `interval_hours` | `24` |
| `retention_count` | `7`（1–30） |
| `destination` | `local`（可改为 S3 远程） |

### 图床（`imagebed`）

接口：`GET / PUT /api/v1/admin/settings/imagebed`、`PUT .../config`、`PUT .../compression`、`POST .../authorization`

| 字段 | 默认 | 说明 |
| --- | --- | --- |
| `enabled` | `false` | 图床总开关 |
| `compression_enabled` | `true` | 新上传图片转 WebP，不保留原图 |
| `public_base_url` | 继承站点公网地址 | 图床短链使用的外部地址 |
| `max_imagebed_bytes` | 继承 `RDRIVE_MAX_IMAGEBED_BYTES`（50 MiB） | 图床单张上限 |

授权信息通过图床设置接口返回，包含是否已配置、前后缀脱敏展示、权限范围、创建 / 最近使用 / 过期时间。

### 分享策略

分享的密码、过期、访问次数等按链接配置；默认回收站保留天数与清理由站点设置和维护任务控制。

## 配置优先级

```text
请求参数（如上传冲突策略）
        │ 覆盖
数据库中的站点设置（Web 设置页）
        │ 覆盖
环境变量（首次启动 / 运行参数）
        │ 覆盖
内置默认值
```

并非所有字段都能在页面修改：路径、S3 凭据、媒体工具路径等仍以环境变量为准；启动后以数据库设置为准的字段（如站点标题、图床公网地址、存储后端）修改后立即生效，无需重启。

## 相关页面

- [部署指南](/guide/deploy)
- [存储与备份](/web/storage-backup)
- [图床与 PicGo](/web/imagebed)
- [架构设计](/reference/architecture)
