<p align="center">
  <img src="https://raw.githubusercontent.com/rdrive-app/rdrive/refs/heads/main/docs/assets/logo.png" width="180" alt="RDrive logo" />
</p>

<h1 align="center">RDrive Docs</h1>

<p align="center">RDrive Web 端与 Android App 端的完整文档</p>

<p align="center">
  <a href="https://rdrive.geekfans.org"><img src="https://img.shields.io/badge/docs-online-0ea5e9?style=for-the-badge" alt="docs" /></a>
  <a href="https://github.com/rdrive-app/rdrive"><img src="https://img.shields.io/badge/server-github-111827?style=for-the-badge&logo=github" alt="server" /></a>
  <a href="https://github.com/rdrive-app/rdrive-app"><img src="https://img.shields.io/badge/app-github-111827?style=for-the-badge&logo=github" alt="app" /></a>
</p>

---

## 快速入口

- 在线文档：<https://rdrive.geekfans.org>
- 服务端仓库：<https://github.com/rdrive-app/rdrive>
- App 仓库：<https://github.com/rdrive-app/rdrive-app>

## 分支说明

- `doc`：文档源文件（VitePress）与 `docs-pages` 发布工作流
- `pages`：由工作流自动构建并发布的静态站点
- `main`：RDrive 服务端源码

## 本地预览

```bash
pnpm --dir docs install
pnpm --dir docs docs:dev
```

构建：

```bash
pnpm --dir docs docs:build
```
