# 图床与 PicGo

RDrive 内置一个可选的图床模块，既可以在网页中上传图片，也可以作为 PicGo 兼容图床被笔记软件、截图工具等直接调用。**图床默认关闭**。

## 启用图床

1. 以管理员登录 Web 端，进入“设置 → 图床”。
2. 打开“启用图床”。
3. 按需设置公网地址、单张上传上限与图像压缩。
4. 开启后，左侧栏出现“图床”入口。

关闭图床后：

- 侧栏入口隐藏，不再允许上传。
- 所有 `/i/...` 图床短链立即无法访问。
- 已上传的图片仍保存在隐藏目录 `.图床` 中，重新开启后恢复访问。

## 图片保存位置

图床图片统一保存到“我的空间”根目录下的隐藏目录 **`.图床`**：

- 名称以 `.` 开头，目录列表中不直接展示。
- 图床图片**不会**出现在相册、视频、音乐等媒体视图，也不会出现在 App 的相册页。
- 图床只用于图片托管，不提供网盘文件的浏览、分享或删除能力。

## 图床设置项

| 设置 | 说明 |
| --- | --- |
| 启用图床 | 总开关，默认关闭 |
| 公网地址 | 生成短链使用的站点地址，例如 `https://drive.example.com`；留空时按请求 Host 推导 |
| 单张上传上限 | 单张图片的最大字节数，默认 50 MiB |
| 图像压缩 | 默认开启；开启时新上传图片转为 WebP 保存，不保留原图 |
| 上传地址 | 原生 multipart 上传接口 `/api/v1/imagebed/upload` |
| PicGo 兼容地址 | `/api/v1/picgo`（完整上传接口为 `/api/v1/picgo/upload`） |
| Authorization | 显示当前图床令牌（前缀 `rdi_img_`）；可查看与重置 |

所有设置均保存在 SQLite，可在页面中直接修改。图床公网地址与单张上限属于图床设置，不在“站点与上传”中。

## 图像压缩

- **默认开启**。开启时，新上传的图片会转换为 WebP 后保存，不保留原尺寸原图：
  - 最长边不超过 2560 px，质量 q82，去除元数据。
  - GIF 使用 `gif2webp -lossy` 转为动态 WebP。
  - APNG 不参与压缩，直接拒绝压缩请求。
  - 压缩失败时本次上传失败，不会悄悄保存原图。
- **关闭后**：新上传的图片按原样保存。
- **只影响新上传**：开关不会改写已经上传过的图片；历史图片保持上传时的形态，不提供批量回压功能。
- 依赖 Docker 镜像内置的 `ffmpeg`、`cwebp`（以及 GIF 的 `gif2webp`）。

## 短链

上传成功后返回形如：

```text
https://drive.example.com/i/FSVo48a2.png
```

v0.5.0 起，压缩新上传的图片时，短链保留上传时的扩展名。例如上传 PNG 后，地址仍可能以 `.png` 结尾，但返回的内容是 WebP，响应头为 `Content-Type: image/webp`。迁移或下载时请以响应头判断格式，不要只看后缀。

- 短链由随机字符串加扩展名组成，更简洁且便于迁移。
- 访问 `/i/{短链}.{扩展名}` 返回带正确 `Content-Type` 的图片本身，`Cache-Control` 为不可变缓存，并支持 `ETag` / `If-None-Match` 与 `Range`。
- 图片删除（移入回收站）后短链立即失效。
- 图床短链与分享链接（`/s/{token}`）是两套独立机制：前者直接返回图片，后者是带页面与权限控制的分享。

## 上传令牌（Authorization）

- 图床使用独立令牌，而不是登录会话 Cookie。
- 令牌以 `rdi_img_` 开头，在“设置 → 图床”中可查看前缀 / 后缀，并可重置。
- 重置需要输入当前登录密码；重置后旧令牌立即失效。
- 令牌只拥有图床上传能力，不能浏览、删除或分享网盘中的其他文件。
- 调用上传接口时在请求头携带：

```http
Authorization: Bearer rdi_img_xxxxxxxxxxxxxxxx
```

## 原生上传接口

```http
POST /api/v1/imagebed/upload
Authorization: Bearer rdi_img_...
Content-Type: multipart/form-data
Idempotency-Key: <可选，幂等键>
```

表单字段：

| 字段 | 说明 |
| --- | --- |
| `file` | 必填，一次只能上传一张图片 |
| `expires_at` | 可选，短链过期时间 |

成功返回 `201 Created`，响应包含图片短链、名称、类型、大小、宽高、扩展名等信息。支持 PNG、JPEG、GIF、WebP、AVIF。

## PicGo 兼容接口

PicGo 及兼容的笔记软件（如 quiet.md）可以直接把 RDrive 配置为图床：

| 配置项 | 值 |
| --- | --- |
| API 地址 | `http://<服务器地址>:2778/api/v1/picgo` |
| 上传接口 | `POST /api/v1/picgo/upload` |
| 心跳接口 | `POST /api/v1/picgo/heartbeat` |
| 认证 | `Authorization: Bearer rdi_img_...` |

上传请求为 `multipart/form-data`，文件名可使用 `files` 或 `file`，支持一次上传多张图片；可选携带 `Idempotency-Key`。兼容入口不接受带 `Origin` 头的浏览器跨域请求，仅面向本机工具与 CLI。

成功响应（HTTP 200）：

```json
{
  "success": true,
  "result": [
    "https://drive.example.com/i/FSVo48a2.webp"
  ],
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

部分失败时，成功项仍会出现在 `result` 与 `items` 中，失败项在 `items` 中带 `error` 字段，`success` 为 `true`（只要至少有一张成功）；全部失败时返回对应的错误状态码且 `success` 为 `false`。

心跳接口在图床开启时返回：

```json
{ "success": true, "result": "alive" }
```

图床关闭时心跳接口返回 403。

## 图床页面与 API

- 网页“图床”页列出已上传图片、短链与上传入口；点击图片可预览，但**不会默认选中短链**，需要复制时手动点击。
- 图床提供单独的管理接口：
  - `GET /api/v1/imagebed/images`：列出图片
  - `DELETE /api/v1/imagebed/images/{id}`：删除图片（进入回收站，短链立即失效）
  - `POST /api/v1/imagebed/images`：使用登录会话从网页上传
- 图床设置接口：
  - `GET/PUT /api/v1/admin/settings/imagebed`
  - `PUT /api/v1/admin/settings/imagebed/config`
  - `PUT /api/v1/admin/settings/imagebed/compression`
  - `POST /api/v1/admin/settings/imagebed/authorization`

## 常见问题

### quiet.md 提示“请检查图床的本机接口地址”

确认填写的地址是 `http://127.0.0.1:2778/api/v1/picgo`（不是 `/api/v1/picgo/upload`），并且已经在 Web 设置中开启图床、复制了完整的 `rdi_img_` 令牌。

### 上传后图片在哪？

在网盘根目录的隐藏目录 `.图床` 中，不会出现在普通目录列表与相册视图里。

### 开启压缩后还能拿到原图吗？

不能。开启压缩后新上传的图片只保存压缩后的 WebP，不保留原图；历史已上传图片不受影响。

## 相关页面

- [Web 端功能总览](/web/)
- [配置项](/reference/configuration)
- [API 概览](/reference/api)
