# 架构设计

RDrive 是一个 Rust workspace：Axum 提供 HTTP API 与静态资源，SQLite 保存元数据，本地磁盘或 S3 保存对象；React 构建的 Web 端随服务端一起发布；Flutter App 通过同一套 API 访问。

## 进程与二进制

| 入口 | 作用 |
| --- | --- |
| `rdrive` | 主服务：HTTP API、Web 静态页面、SSE 实时事件、媒体与上传处理 |
| `rdrive-worker` | 独立的后台维护进程：周期执行清理、GC、过期数据回收与备份 |
| `rdrive-admin` | 运维命令行：数据库校验 / 备份 / 恢复、备份包校验、S3 远程备份校验与恢复 |
| `rdrive-migrate` | 旧数据迁移预检与导入 |

Docker Compose 默认启动 `rdrive` 与 `rdrive-worker`，二者共享同一个数据目录。主服务设置 `RDRIVE_EXTERNAL_MAINTENANCE=true`，避免与 worker 重复执行周期维护。

## Cargo workspace 结构

```text
rdrive/
├── src/
│   ├── main.rs                 # rdrive 服务入口
│   └── bin/                    # rdrive-worker / rdrive-admin / rdrive-migrate
├── crates/
│   ├── rdrive-domain/          # 领域模型、值对象、错误类型，无框架依赖
│   ├── rdrive-application/     # DriveService 应用服务、用例编排、端口定义与 DTO
│   ├── rdrive-infra/           # SQLite、本地/S3 对象存储、媒体处理、备份恢复、安全实现
│   ├── rdrive-http/            # Axum 路由、处理器、鉴权提取、OpenAPI
│   ├── rdrive-jobs/            # MaintenanceWorker 周期任务
│   └── rdrive-migration/       # 旧版数据预检与迁移
├── migrations/                 # 30 张表，每表一个 SQL 文件
├── web/                        # React + Vite + Tailwind 前端
└── tests/                      # 集成测试与 OpenAPI 契约测试
```

分层依赖方向：

```text
rdrive-http ──► rdrive-application ──► rdrive-domain
                     │
                     ▼
                rdrive-infra（实现 application 定义的端口）
rdrive-jobs ──► rdrive-application
```

应用层通过端口（trait）依赖存储、对象存储与媒体处理，基础设施层提供具体实现。这属于典型的端口-适配器（六边形）风格：HTTP 与后台任务共享同一套应用服务，不直接操作数据库；`rdrive-admin` 等 CLI 负责运维级的数据库与备份包操作。

## 设计模式与约定

| 关注点 | 做法 |
| --- | --- |
| 分层 | `domain` 纯模型；`application` 用例 + 端口；`infra` 适配器；`http` 传输层 |
| 鉴权 | 统一提取器：Cookie 会话或 Bearer Token；图床使用独立令牌 `rdi_img_` |
| 幂等 | 上传与同步变更支持 `Idempotency-Key` / 设备 `request_id`，结果写入 `request_results` |
| 去重 | 内容寻址：`blobs` 按 SHA-256 唯一；`files` 是“所有者+空间+blob”的逻辑去重映射 |
| 引用 | 目录项是 `nodes`，同一对象可被多个目录引用；删除只删引用，最后一个引用释放后进入 GC |
| 异步任务 | `jobs` 记录任务状态、租约与重试；`outbox_events` 保证领域变更可被可靠投递（SSE、同步） |
| 事件流 | 变更写入 outbox 后推送到 `/api/v1/events`（SSE） |
| 同步 | 设备通过 `sync_changes` 增量变更与 `sync_snapshots` 快照同步；变更带墓碑 |
| 隔离 | `nodes.space` 区分 `default` 与 `private`，私密空间媒体不进入默认空间查询 |
| 回收 | 软删除（`in_trash` + `trash_root_id`）后再物理清理；对象按引用计数 GC |
| 路径隐藏 | `.图床` 目录通过视图 `ordinary_nodes` 从普通目录查询中排除 |

## 数据模型（30 张表）

每张表一个迁移文件，位于 `migrations/`。按领域分组如下：

### 账号与安全（4）

| 表 | 作用 |
| --- | --- |
| `users` | 账号、密码哈希（Argon2id）、配额、头像、角色 |
| `sessions` | 登录会话、设备信息与过期时间 |
| `api_tokens` | 设备 / 接口访问令牌 |
| `security_events` | 登录、密码修改等安全事件记录 |

### 节点与对象（6）

| 表 | 作用 |
| --- | --- |
| `nodes` | 目录树节点（文件夹 / 文件），含回收站、收藏、最近访问与空间标记 |
| `files` | 逻辑文件记录：所有者 + 空间 + blob 的唯一映射，实现去重 |
| `blobs` | 内容寻址对象：SHA-256、大小、引用计数、存储后端 `storage_id` 与访问状态 |
| `node_versions` | 文件历史版本 |
| `resource_links` | 通用关联：相册条目、分享目标、收藏、实况照片配对等 |
| `storage_gc_queue` | 待回收对象队列 |

### 上传与任务（4）

| 表 | 作用 |
| --- | --- |
| `upload_sessions` | 分片上传会话与状态 |
| `upload_parts` | 已上传分片记录，用于续传与合并 |
| `jobs` | 后台任务队列（解析、迁移、清理等），支持租约与重试 |
| `request_results` | 幂等请求结果缓存 |

### 媒体（3）

| 表 | 作用 |
| --- | --- |
| `media_assets` | 解析后的媒体资产（图片、视频、音频、实况照片）与元信息 |
| `media_derivatives` | 衍生文件：缩略图、预览图、实况动态片段与封面 |
| `collections` | 相册集合 |

### 分享（2）

| 表 | 作用 |
| --- | --- |
| `share_links` | 分享链接：token、目标、密码哈希、限制与权限 |
| `share_grants` | 访客解锁后获得的短期授权 |

### 图床（1）

| 表 | 作用 |
| --- | --- |
| `image_publications` | 图床图片发布记录：短链 slug、扩展名、代表形态、状态与过期时间 |

### 设备与同步（5）

| 表 | 作用 |
| --- | --- |
| `devices` | 已配对 / 注册设备 |
| `device_pairings` | 配对码与配对过程 |
| `device_assets` | 设备端已备份媒体指纹与云端节点映射 |
| `sync_changes` | 增量同步变更日志（含墓碑） |
| `sync_snapshots` | 同步快照元数据 |

### 私密空间与系统（5）

| 表 | 作用 |
| --- | --- |
| `vault_grants` | 私密空间解锁授权（短期有效） |
| `backup_object_pins` | 备份期间固定对象，避免 GC 误删 |
| `storage_migration_items` | 存储迁移项与状态 |
| `outbox_events` | 领域事件出站表（SSE、同步、异步处理） |
| `schema_meta` | schema 版本与元数据 |

合计：4 + 6 + 4 + 3 + 2 + 1 + 5 + 5 = **30 张表**。

> 设计目标是把表数量控制在 20 张左右的复杂度区间内；受历史版本、存储迁移、备份固定、同步、幂等、私密授权、图床等独立生命周期影响，最终保留 30 张。每张表只承担一个明确职责，避免把生命周期不同的数据硬塞进一张宽表。

## 上传与去重流程

```text
客户端
  │ 1. preflight / plan（判断秒传或分片）
  │ 2. POST /uploads 创建会话
  │ 3. PUT  /uploads/{id}/parts/{n} 逐片上传
  │ 4. POST /uploads/{id}/complete?policy=...
  ▼
应用服务 DriveService
  ├─ 按 SHA-256 查找当前 owner/space 下已有 blob → 命中则直接建立引用（秒传 / 去重）
  ├─ 未命中：写入对象存储 → 插入 blobs / files / nodes → 记录版本
  ├─ 写 outbox_events → SSE 通知页面
  └─ 触发媒体解析任务（jobs）
```

冲突策略 `strict` / `keep_both` / `overwrite` 在合并阶段决定同名节点的处理方式。

## 媒体处理管线

```text
上传完成
  ▼
媒体识别（MIME / 扩展名 / 实况配对）
  ▼
元信息解析（ffprobe / EXIF 等）→ media_assets
  ▼
衍生文件生成（ffmpeg / cwebp / heif-convert / gif2webp）→ media_derivatives
  ├─ preview_web 2048
  ├─ thumb_md 1024
  ├─ thumb_sm 512
  └─ motion_preview / motion_poster（实况）
```

缺少外部工具时对应衍生文件失败或回退 JPEG，不阻塞普通上传。解析结果持久化，读取时回放。

## 同步与实时事件

- App 通过 `devices/sync/bootstrap` 获取目录快照，随后用 `devices/sync/delta` 拉取变更。v0.5.0 的普通空间在断网时只读，不会通过 `devices/sync/mutations` 回放离线操作。详见[设备与同步](/reference/api#设备与同步)。
- 每个变更写入 `sync_changes` 并带自增序列；删除产生墓碑，避免其他设备“复活”已删除内容。
- 领域写入同时产生 `outbox_events`，由处理逻辑推送到 SSE（`/api/v1/events`），或用于同步通知。
- `request_results` 保证同一设备请求重放不会重复执行。

## 安全

- 密码使用 Argon2id 哈希；会话 Cookie 为 HttpOnly，可设置 `RDRIVE_COOKIE_SECURE=true`；App 使用 Bearer Token 并存入系统安全存储。
- 分享、私密空间、图床各自使用独立凭据 / 授权：
  - 分享密码独立哈希，解锁后发短期 grant。
  - 私密空间独立密码，解锁 grant 有效期约 30 分钟。
  - 图床 `rdi_img_` 令牌仅能上传，不能读写其他文件。
- 私密空间与默认空间在数据层按 `space` 隔离，媒体、搜索、分享与同步查询均排除私密空间。
- 分享管理严格按所有者过滤，用户只能查看与管理自己创建的链接。
- 匿名公开接口仅限分享 token 与图床短链，均不暴露目录列表。

## 部署拓扑

```text
浏览器 / App
   │ HTTPS（反向代理）
   ▼
rdrive（Axum：/api/v1、/i/、/s/、Web 静态资源）
   │
   ├─ SQLite：data/rdrive.db
   ├─ 本地对象：data/objects 或 S3 兼容存储
   ├─ 衍生文件与缓存：data 目录下
   └─ rdrive-worker：周期维护与备份
```

## 相关页面

- [配置项](/reference/configuration)
- [API 概览](/reference/api)
- [存储与备份](/web/storage-backup)
