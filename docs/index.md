---
layout: home

hero:
  name: RDrive
  text: 自托管文件中心 · 媒体工作台 · 相册备份
  tagline: Rust 服务端、React Web 与 Flutter Android App 共用同一套账号、去重、媒体与同步能力。
  image:
    src: /logo.png
    alt: RDrive
  actions:
    - theme: brand
      text: 快速开始
      link: /guide/getting-started
    - theme: alt
      text: 部署指南
      link: /guide/deploy
    - theme: alt
      text: 查看 App 端
      link: /app/

features:
  - icon: 🗂️
    title: 文件与媒体空间
    details: 我的空间、最近访问、收藏、回收站、历史版本、全局去重与引用模式，覆盖日常文件整理。
  - icon: 🖼️
    title: 媒体工作台
    details: 相册、视频、音乐、Live Photo、EXIF/GPS 元数据、内嵌地图、Memories、Stacks 与重复媒体。
  - icon: 🔗
    title: 分享与私密空间
    details: 短链、密码、有效期、访问与下载限制；独立密码解锁的私密空间与默认空间隔离。
  - icon: 🖼️
    title: 图床与 PicGo
    details: 可开关图床、PicGo 兼容接口、独立 Authorization、短链访问与默认开启的 WebP 压缩。
  - icon: 💾
    title: 存储与备份
    details: 本地磁盘或单个 S3 兼容后端、对象迁移校验、定时备份与安全恢复。
  - icon: 📱
    title: Android 相册备份
    details: 后台自动备份、按相册筛选、Wi-Fi / 充电条件、双端点网络切换与后台保活指引。
---

## 文档导航

| 我想… | 从这里开始 |
| --- | --- |
| 第一次部署并运行 RDrive | [快速开始](/guide/getting-started) · [部署指南](/guide/deploy) |
| 了解 Web 端功能 | [Web 端功能总览](/web/) |
| 配置图床与 PicGo | [图床与 PicGo](/web/imagebed) |
| 管理存储、迁移和备份 | [存储与备份](/web/storage-backup) |
| 在 Android 手机上使用 App | [App 端功能总览](/app/) |
| 让 App 在后台自动备份相册 | [相册备份与后台同步](/app/photo-backup) |
| 自己构建或发布 App | [App 构建与发布](/app/build-release) |
| 排查问题或理解实现 | [架构设计](/reference/architecture) · [常见问题](/reference/faq) |

## 相关仓库

| 仓库 | 说明 |
| --- | --- |
| [rdrive-app/rdrive](https://github.com/rdrive-app/rdrive) | Rust 服务端、Web 管理界面、维护工具与 OpenAPI |
| [rdrive-app/rdrive-app](https://github.com/rdrive-app/rdrive-app) | Flutter Android 客户端与 APK 发布 |

::: tip 文档分支
本站点由 `doc` 分支构建，并自动发布到 `pages` 分支与 `https://rdrive.geekfans.org`。
:::
