# 快速开始

RDrive 是一个自托管的文件中心、媒体工作台和相册备份服务，由服务端、Web 端和 Android App 三部分组成。

| 组件 | 技术栈 | 职责 |
| --- | --- | --- |
| RDrive 服务端 | Rust、Axum、SQLite | 提供 HTTP API、Web 静态页面、媒体解析、上传会话、定时任务与维护 |
| RDrive Web | React、Vite、Tailwind CSS | 完整的文件管理、相册 / 视频 / 音乐、文档预览、分享、图床与系统设置 |
| RDrive App | Flutter（Android 优先） | 相册自动备份、媒体浏览、双向传输、移动端分享与私密空间 |

```text
RDrive App（Flutter / Android）──┐
                                  ├─► RDrive 服务端（/api/v1、/i/、/s/）─► SQLite + 本地磁盘 / S3
Web 浏览器（React）───────────────┘            │
                                                 └─► 媒体解析（ffmpeg、cwebp、gif2webp、heif-convert）
```

RDrive App 只负责移动端体验；服务端初始化、存储后端、图床和站点设置都在 Web 端完成。

## 5 分钟跑通

### 1. 启动服务端

```bash
git clone https://github.com/rdrive-app/rdrive.git
cd rdrive
cp .env.example .env
sudo install -d -o 10001 -g 10001 ./rdrive-data ./rdrive-data/backups
docker compose up -d
```

打开 `http://127.0.0.1:2778`，按页面提示创建管理员账号。完整部署、HTTPS 与反向代理说明见 [部署指南](/guide/deploy)。

### 2. 使用 Web 端

登录后即可在“我的空间”上传文件、创建目录、收藏或分享。相册、视频、音乐和文档会随上传自动识别；需要图床时，在“设置 → 图床”中开启。

### 3. 连接 Android App

从 [GitHub Releases](https://github.com/rdrive-app/rdrive-app/releases) 下载 `rdrive-vX.Y.Z-android-arm64.apk` 安装。首次打开填写服务器地址：

- Android 模拟器访问宿主机：`http://10.0.2.2:2778`
- 真机访问局域网服务：`http://<电脑局域网 IP>:2778`
- 通过域名访问：`https://drive.example.com`

App 使用 Web 端创建的管理员账号登录，**不提供**服务端初始化入口。详见 [App 端功能总览](/app/)。

### 4. 开启相册备份

在 App 中进入相册备份，按需授权相册权限，选择同步相册、照片 / 视频、Wi-Fi 与充电条件。之后可在“同步中心”查看状态，在“设置 → 后台保活”查看各厂商的后台配置指引。详见 [相册备份与后台同步](/app/photo-backup)。

## Web 端与 App 端的分工

| 场景 | 推荐入口 |
| --- | --- |
| 初始化管理员、修改站点设置、配置存储 / 图床 | Web 端 |
| 完整文件管理、文档预览与编辑、分享管理 | Web 端 |
| 图床上传、PicGo 兼容接口与图片压缩 | Web 端 |
| 手机相册自动备份、后台增量扫描 | App 端 |
| 外出时浏览媒体、下载 / 上传、分享给其他 App | App 端 |
| 设备配对与同步凭据 | Web 端“设备与同步” + App“网络设置” |

## 接下来读什么

- 部署到服务器：[部署指南](/guide/deploy)
- Web 端能力：[功能总览](/web/)、[媒体与文档](/web/media)、[图床与 PicGo](/web/imagebed)
- App 端能力：[功能总览](/app/)、[相册备份与后台同步](/app/photo-backup)、[传输、网络与分享](/app/transfers-network)
- 配置与实现：[架构设计](/reference/architecture)、[配置项](/reference/configuration)、[API 概览](/reference/api)
