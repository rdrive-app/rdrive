import { defineConfig } from "vitepress";

export default defineConfig({
  title: "RDrive",
  description: "RDrive 自托管文件中心、媒体工作台与 Android 相册备份客户端的完整文档",
  lang: "zh-CN",
  base: "/",
  cleanUrls: true,
  lastUpdated: true,
  sitemap: {
    hostname: "https://rdrive.geekfans.org",
  },
  head: [
    ["link", { rel: "icon", type: "image/png", href: "/logo.png" }],
    ["meta", { name: "theme-color", content: "#0666eb" }],
  ],
  themeConfig: {
    siteTitle: "RDrive Docs",
    logo: "/logo.png",
    nav: [
      { text: "首页", link: "/" },
      { text: "快速开始", link: "/guide/getting-started" },
      { text: "部署指南", link: "/guide/deploy" },
      { text: "Web 端", link: "/web/" },
      { text: "App 端", link: "/app/" },
      { text: "参考", link: "/reference/architecture" },
    ],
    sidebar: {
      "/guide/": [
        {
          text: "开始使用",
          items: [
            { text: "项目概览", link: "/guide/getting-started" },
            { text: "部署指南", link: "/guide/deploy" },
          ],
        },
      ],
      "/web/": [
        {
          text: "Web 端",
          items: [
            { text: "功能总览", link: "/web/" },
            { text: "媒体与文档", link: "/web/media" },
            { text: "图床与 PicGo", link: "/web/imagebed" },
            { text: "分享与私密空间", link: "/web/sharing-vault" },
            { text: "存储与备份", link: "/web/storage-backup" },
          ],
        },
      ],
      "/app/": [
        {
          text: "App 端",
          items: [
            { text: "功能总览", link: "/app/" },
            { text: "相册备份与后台同步", link: "/app/photo-backup" },
            { text: "传输、网络与分享", link: "/app/transfers-network" },
            { text: "构建与发布", link: "/app/build-release" },
          ],
        },
      ],
      "/reference/": [
        {
          text: "参考",
          items: [
            { text: "架构设计", link: "/reference/architecture" },
            { text: "配置项", link: "/reference/configuration" },
            { text: "API 概览", link: "/reference/api" },
            { text: "常见问题", link: "/reference/faq" },
          ],
        },
      ],
    },
    socialLinks: [
      { icon: "github", link: "https://github.com/rdrive-app/rdrive" },
    ],
    editLink: {
      pattern: "https://github.com/rdrive-app/rdrive/edit/doc/docs/:path",
      text: "在 GitHub 编辑此页",
    },
    lastUpdated: {
      text: "最后更新",
    },
    docFooter: {
      prev: "上一篇",
      next: "下一篇",
    },
    outline: {
      level: [2, 3],
      label: "本页目录",
    },
    search: {
      provider: "local",
    },
    footer: {
      message: "RDrive 使用 AGPL-3.0 许可证开源",
      copyright: "Copyright © RDrive",
    },
  },
});
