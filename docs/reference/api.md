# API 概览

RDrive 的 HTTP API 基路径为 `/api/v1`，健康检查为 `GET /api/v1/health`。完整的请求 / 响应定义见仓库中的 [docs/openapi.yaml](https://github.com/rdrive-app/rdrive/blob/main/docs/openapi.yaml)。

## 认证

| 调用方 | 方式 |
| --- | --- |
| Web 浏览器 | 登录后由服务端下发 HttpOnly Cookie（`/api/v1/auth/login`） |
| App / 原生客户端 | 登录获取 Bearer Token，携带 `Authorization: Bearer <token>` |
| 图床 / PicGo | 独立图床令牌 `Authorization: Bearer rdi_img_...` |
| 分享访客 | 公开接口，不需要登录；带密码的分享先解锁获得短期 grant |

公开接口：`/api/v1/health`、`/api/v1/site`、`/api/v1/capabilities`、`/api/v1/auth/initialize`（仅首次）、`/api/v1/auth/login`、`/api/v1/public/links/...`、`/api/v1/picgo/heartbeat`、`/i/...`、`/s/...`。

## 错误响应

业务错误统一使用如下包络：

```json
{
  "error": {
    "code": "not_found",
    "message": "文件不存在"
  }
}
```

常见状态码：`400`（参数错误）、`401`（未认证 / 会话过期）、`403`（无权限 / 功能未开启）、`404`（不存在）、`409`（冲突，如版本 ETag 不一致）、`413`（超过上传上限）、`500`（内部错误）。

## 主要接口分组

### 站点与认证

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/site` | 公开站点信息（标题等） |
| GET | `/capabilities` | 服务端能力标记 |
| POST | `/auth/initialize` | 首次初始化管理员（已初始化后不可用） |
| POST | `/auth/login` | 登录 |
| POST | `/auth/logout` | 退出会话 |
| GET | `/auth/me` | 当前用户信息 |
| PUT | `/auth/password` | 修改密码 |
| GET | `/auth/sessions` | 已登录设备 / 会话 |
| POST | `/auth/sessions/revoke-others` | 撤销其他会话 |
| DELETE | `/auth/sessions/{id}` | 撤销指定会话 |
| GET | `/auth/security-events` | 安全事件 |
| GET / PUT / DELETE | `/auth/avatar` | 读取 / 上传 / 删除头像 |

### 节点与文件

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET / POST | `/nodes` | 列出目录 / 创建节点 |
| POST | `/nodes/folders` | 新建文件夹 |
| GET | `/nodes/favorites` | 收藏列表 |
| GET | `/nodes/recent` | 最近访问 |
| GET | `/nodes/search` | 在普通空间跨目录搜索文件名和文件夹名。传 `q`，可选 `limit` 和 `cursor`；下一页沿用原关键词和响应中的 `next_cursor` |
| POST | `/nodes/archive/download` | 多选打包 ZIP 下载 |
| POST | `/nodes/batch/copy` / `/nodes/batch/move` / `/nodes/batch/trash` | 批量复制 / 移动 / 删除（引用模式） |
| GET | `/nodes/{id}/content` | 文件内容，支持 `Range` |
| GET | `/nodes/{id}/original-info` | 原始文件信息 |
| GET | `/nodes/{id}/versions` | 历史版本列表 / 恢复 |
| GET | `/nodes/{id}/metadata` | 节点元数据 |
| GET | `/nodes/{id}/derivatives/{profile}` | 缩略图 / 预览图 / 实况动态片段 |
| GET / DELETE | `/trash` | 回收站列表 / 清空 |
| POST | `/trash/restore`、`/trash/purge` | 恢复 / 彻底删除 |

### 上传

1. 预检 / 秒传：
   - `POST /uploads/preflight`
   - `POST /uploads/plan`
   - `POST /uploads/instant`
2. 创建会话：`POST /uploads`，请求体包含 `parent_id`、`name`、`size_bytes`、`mime_type`、可选 `chunk_size`。
3. 分片：
   - `GET /uploads/{id}/parts` 查询已传分片
   - `PUT /uploads/{id}/parts/{part_no}` 上传分片
   - `POST /uploads/{id}/check` 校验已上传分片
4. 合并：`POST /uploads/{id}/complete?policy=strict|keep_both|overwrite`
5. 取消：`DELETE /uploads/{id}`

### 分享

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET / POST | `/shares` | 我的分享列表 / 创建分享 |
| DELETE | `/shares/{id}` | 撤销分享 |
| PUT | `/shares/{id}/password` | 重置分享密码 |
| GET | `/public/links/{token}` | 公开分享信息 |
| POST | `/public/links/{token}/unlock` | 输入分享密码解锁 |
| GET | `/public/links/{token}/items` | 分享条目 |
| GET | `/public/links/{token}/content` | 分享内容（含 Range） |
| POST | `/public/links/{token}/upload` | 向允许上传的分享上传 |

创建分享请求支持 `node_id`、`node_ids`、`collection_id`、`password`、`expires_at`、`max_views`、`max_downloads`、`permissions`、`upload`（上传策略）。

### 媒体

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/media` | 媒体列表 |
| GET | `/media/timeline` | 时间线 |
| GET | `/media/map` | 地理分布 |
| GET | `/media/stacks` | RAW / 连拍分组 |
| GET | `/media/duplicates` | 重复媒体 |
| GET | `/media/memories` | Memories |
| PATCH | `/media/{asset_id}` | 更新媒体信息 |
| POST | `/media/batch/trash` | 批量移入回收站 |
| POST | `/media/live-photo/finalize` | 手动完成实况照片配对 |
| POST | `/media/reconcile` | 重新对账媒体索引 |

### 文档

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET / POST | `/documents` | 文档列表 / 创建 |
| GET | `/documents/{id}` | 读取文档（带 ETag） |
| PUT | `/documents/{id}` | 保存文档（携带 ETag 防并发覆盖，产生版本） |

### 私密空间

所有私密空间接口都需要先解锁：

```text
GET  /vault/status
POST /vault/setup
POST /vault/unlock
POST /vault/lock
PUT  /vault/password
GET  /vault/nodes
POST /vault/nodes/folders
POST /vault/nodes/batch/trash
GET  /vault/nodes/{id}/content
POST /vault/trash/restore
POST /vault/trash/purge
POST /vault/uploads
POST /vault/uploads/preflight
POST /vault/uploads/instant
GET  /vault/uploads/{id}/parts
PUT  /vault/uploads/{id}/parts/{part_no}
POST /vault/uploads/{id}/check
POST /vault/uploads/{id}/complete
```

### 设备与同步

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/devices` | 设备列表 |
| POST | `/devices/pairing-codes` | 生成配对码 |
| POST | `/devices/pair` | 使用配对码配对 |
| POST | `/devices/register` | 注册设备 / 同步凭据 |
| DELETE | `/devices/{id}` | 撤销设备 |
| POST | `/devices/assets/reconcile` | 设备媒体对账 |
| GET | `/devices/sync/bootstrap` | 首次同步快照 |
| GET | `/devices/sync/delta` | 增量拉取 |
| POST | `/devices/sync/mutations` | 提交幂等变更；App v0.5.0 不使用此接口提交离线操作 |
| GET / POST | `/devices/sync/profiles` | 列出或创建当前设备的同步配置 |

### 同步快照协议 v2

1. 请求 `GET /api/v1/devices/sync/bootstrap?protocol=2&limit=100`。首次请求不带快照 ID 和游标。
2. 当 `has_more` 为真时，保留 `protocol=2`，传入同一个 `snapshot_id` 和上一页的 `next_cursor`（参数名为 `cursor`）。节点、集合和成员可能分布在不同页，不能根据某个数组为空判断结束。
3. 收齐快照后，用 `high_water` 作为 `GET /api/v1/devices/sync/delta` 的 `after`，随后用返回的 `cursor` 继续拉取，直到 `has_more` 为假，再切换本地索引。
4. 快照或增量游标失效（HTTP 410）时，保留旧索引供只读浏览，重新获取完整快照。

### 图床与 PicGo

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| POST | `/imagebed/upload` | 原生上传（Bearer 图床令牌），字段 `file`，可带 `expires_at`，支持 `Idempotency-Key` |
| POST | `/picgo/upload` | PicGo 兼容上传（multipart，字段 `files` / `file`，支持多文件） |
| POST | `/picgo/heartbeat` | PicGo 心跳（图床开启时返回 `{"success":true,"result":"alive"}`） |
| POST | `/imagebed/images` | 使用登录会话从 Web 上传 |
| GET | `/imagebed/images` | 图床图片列表 |
| DELETE | `/imagebed/images/{id}` | 删除图床图片（短链失效） |
| GET | `/i/{filename}` | 公开图片短链（无需认证） |

PicGo 兼容上传响应：

```json
{
  "success": true,
  "result": ["https://drive.example.com/i/FSVo48a2.webp"],
  "items": [
    {
      "imgUrl": "https://drive.example.com/i/FSVo48a2.webp",
      "fileName": "screenshot.webp",
      "type": "rdrive",
      "contentType": "image/webp",
      "size": 183245,
      "width": 2560,
      "height": 1440,
      "extname": ".webp"
    }
  ],
  "message": null
}
```

### 管理设置与维护

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET / PUT | `/admin/settings/site` | 站点与上传设置 |
| GET / PUT | `/admin/settings/storage` | 存储设置 |
| GET / PUT | `/admin/settings/imagebed` | 图床设置 |
| PUT | `/admin/settings/imagebed/config` | 图床公网地址 / 单张上限 |
| PUT | `/admin/settings/imagebed/compression` | 图像压缩开关 `{ "enabled": true }` |
| POST | `/admin/settings/imagebed/authorization` | 重置图床 Authorization（需当前密码） |
| GET / PUT | `/admin/settings/backup` | 备份设置 |
| GET | `/admin/jobs` | 任务列表 |
| POST | `/admin/jobs/{id}/retry` | 重试任务 |
| POST | `/admin/maintenance/cleanup` | 手动触发清理 |
| GET | `/admin/maintenance/storage/usage` | 对象用量 |
| POST | `/admin/maintenance/storage/check` | 存储完整性检查 |
| POST | `/admin/maintenance/storage/migrate` | 迁移存储 |
| POST | `/admin/maintenance/media/rebuild` | 重建媒体索引 |

## SSE 实时事件

```http
GET /api/v1/events
Accept: text/event-stream
```

登录后（Cookie 或 Bearer）订阅当前用户的事件流，用于实时通知上传完成、媒体解析进度、同步变更等。事件由 `outbox_events` 驱动，断线后客户端可重新连接；页面刷新后状态以接口查询为准。

## 相关页面

- [架构设计](/reference/architecture)
- [图床与 PicGo](/web/imagebed)
- [配置项](/reference/configuration)
- [OpenAPI 定义](https://github.com/rdrive-app/rdrive/blob/main/docs/openapi.yaml)
