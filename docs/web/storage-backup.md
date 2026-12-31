# 存储与备份

RDrive 支持本地磁盘与单个 S3 兼容后端，并内置一致性备份与迁移工具。所有存储相关设置都在“设置 → 存储与备份”中完成。

## 存储后端

支持两种后端：

| 后端 | 说明 |
| --- | --- |
| 本地磁盘 `local` | 对象保存在数据目录下的 `objects/` 中，默认方式 |
| S3 兼容 `s3` | 可对接 AWS S3、MinIO、RustFS 等兼容服务 |

当前只支持配置**一个** S3 后端，不支持多个 S3 存储桶同时挂载。

### 切换后端

在设置中选择后端并填写配置后保存：

- 新上传的对象写入新后端。
- 已有对象仍通过其记录的 `storage_id` 从原后端读取，**不会因切换而丢失**。
- 自动迁移不是强制的；可先切换、再在页面中手动执行迁移。
- 上传与读取均由服务端代理到 S3，不提供浏览器直传（预签名），因此无需把 S3 暴露给客户端。

### S3 配置项

| 字段 | 说明 |
| --- | --- |
| `endpoint` | S3 服务地址，如 `http://127.0.0.1:9000` |
| `region` | 区域，默认 `us-east-1` |
| `bucket` | 存储桶名称 |
| `prefix` | 对象键前缀，可留空 |
| `access_key` / `secret_key` | 访问凭据 |

也可以首次启动时通过环境变量 `RDRIVE_STORAGE_BACKEND` 与 `RDRIVE_S3_*` 指定初始值；之后以数据库中的设置为准。

### 存储维护

“存储与备份”页面提供三个操作：

| 操作 | 接口 | 作用 |
| --- | --- | --- |
| 查看用量 | `GET /api/v1/admin/maintenance/storage/usage` | 统计对象数量与占用空间 |
| 检查完整性 | `POST /api/v1/admin/maintenance/storage/check` | 校验对象是否存在、是否可读 |
| 迁移存储 | `POST /api/v1/admin/maintenance/storage/migrate` | 把旧后端中的对象迁移到当前后端，并记录迁移项与 GC 队列 |

迁移失败的对象会保留记录，修复后可重新执行；确认所有引用都已切换后再清理旧后端数据。

## 备份

### 备份内容

一次备份包包含：

- 一致的 SQLite 数据库快照（不是直接复制正在写入的数据库文件）
- 原文件对象
- 用户头像
- SHA-256 清单，用于校验完整性

### 备份设置

| 设置 | 默认值 | 说明 |
| --- | --- | --- |
| 启用定时备份 | 关闭 | 打开后由后台任务按间隔创建备份 |
| 间隔（小时） | 24 | 备份频率 |
| 保留份数 | 7（1–30） | 超出数量的旧备份会被轮转清理 |
| 备份目标 | 本地 | 可选本地目录或远程 S3 |
| 本地目录 | 数据目录下 `backups/` | 本地备份写入位置 |
| S3 备份配置 | — | 独立于对象存储的端点、桶、前缀与凭据 |

备份设置接口：`GET/PUT /api/v1/admin/settings/backup`。

### 恢复

恢复采用**恢复到新目录**的方式，不会覆盖正在使用的线上数据库：

```bash
# 校验备份包
rdrive-admin verify-bundle /path/to/backup

# 恢复本地备份包到新的数据目录
rdrive-admin restore-bundle /path/to/backup /path/to/new-data-dir

# 校验 S3 上的远程备份
rdrive-admin verify-remote-bundle data/rdrive.db <backup-id>

# 把远程备份恢复到新目录
rdrive-admin restore-remote-bundle data/rdrive.db <backup-id> /path/to/new-data-dir
```

恢复完成后，检查新目录内容完整，再把 `RDRIVE_DATA_DIR` 指向新目录并重启服务。

## 对象 GC 与维护

- 删除文件时只删除引用；当某个对象不再被任何节点引用、也不再被备份固定时，进入 `storage_gc_queue`。
- `rdrive-worker` 定期执行维护任务：清理过期上传会话、过期分享、过期私密空间授权、旧版本、同步变更，以及 GC 孤立对象。
- 维护间隔由 `RDRIVE_MAINTENANCE_INTERVAL_SECONDS` 控制（默认 3600 秒）。
- Docker Compose 中主服务设置了 `RDRIVE_EXTERNAL_MAINTENANCE=true`，由独立的 `rdrive-worker` 容器承担周期维护，避免重复执行。
- 也可以在管理页面手动触发清理：`POST /api/v1/admin/maintenance/cleanup`。

## 相关页面

- [部署指南](/guide/deploy)
- [配置项](/reference/configuration)
- [架构设计](/reference/architecture)
- [Web 端功能总览](/web/)
