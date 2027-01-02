# 构建与发布

App 源码位于 [rdrive-app/rdrive-app](https://github.com/rdrive-app/rdrive-app)，使用 Flutter 开发，当前发布 Android arm64 安装包。

## 环境要求

| 工具 | 版本 |
| --- | --- |
| Flutter | 3.50+（CI 固定 3.50.1） |
| Dart | `^3.14.0` |
| JDK | 17 |
| Android SDK | 随 Flutter 配置 |

## 本地运行

```bash
git clone https://github.com/rdrive-app/rdrive-app.git
cd rdrive-app
flutter pub get
flutter run
```

默认服务器地址为 `http://127.0.0.1:2778`：

- Android 模拟器访问宿主机：`http://10.0.2.2:2778`
- 真机访问局域网：`http://<电脑局域网 IP>:2778`

连接前请先在 Web 端初始化管理员账号。App 使用该账号登录，不提供服务端初始化入口。

## 版本号

v0.5.0 的 `pubspec.yaml` 声明为 `0.5.0+500`，加号后是基础构建号。设置页和设备注册使用 `lib/app_version.dart` 中的 `appVersion`，发布前应同步更新两处。

## 检查

```bash
flutter pub get
flutter analyze
flutter test
```

## 构建 APK

调试包：

```bash
flutter build apk --debug
```

发布包（Android arm64，按 ABI 拆分）：

```bash
flutter build apk --release \
  --split-per-abi \
  --target-platform android-arm64
```

产物位于 `build/app/outputs/flutter-apk/app-arm64-v8a-release.apk`，发布时重命名为 `rdrive-vX.Y.Z-android-arm64.apk`。

## 签名

默认的 release 构建使用 debug 签名。正式发布或需要覆盖升级时，需配置同一把发布密钥。

本地构建：创建 `android/key.properties`（已被 Git 忽略）：

```properties
storePassword=***
keyPassword=***
keyAlias=rdrive
storeFile=rdrive-release.jks
```

把密钥库放到 `android/app/rdrive-release.jks`。

CI 发布：在仓库 Secrets 中配置以下变量，工作流会把密钥库写入 `android/app/rdrive-release.jks`、把配置写入 `android/key.properties`：

| Secret | 用途 |
| --- | --- |
| `ANDROID_KEYSTORE_BASE64` | Base64 编码的 JKS 或 PKCS12 密钥库 |
| `ANDROID_KEYSTORE_PASSWORD` | 密钥库密码 |
| `ANDROID_KEY_ALIAS` | 发布密钥别名 |
| `ANDROID_KEY_PASSWORD` | 密钥密码 |

只配置了部分 `ANDROID_KEYSTORE_*` 变量时，发布工作流会直接失败，避免误用 debug 签名。

## 持续集成

### CI

`.github/workflows/ci.yml` 在推送到 `main` 与 Pull Request 时运行：

1. 安装 JDK 17 与 Flutter 3.50.1
2. `flutter pub get`
3. `flutter analyze`
4. `flutter test`

该工作流可被发布流程复用（`workflow_call`）。

### 发布

`.github/workflows/release.yml`：

- 触发条件：推送 `v*` 标签，或手动 `workflow_dispatch`。
- 先复用 CI 验证项目。
- 然后构建 Android arm64 release APK，产物名 `rdrive-vX.Y.Z-android-arm64.apk`。
- 推送到 `v*` 标签时自动创建 / 更新 GitHub Release 并附加 APK；手动触发只生成 Actions artifact（保留 7 天），不创建 Release。
- 标签构建使用去掉 `v` 的标签名作为 `--build-name`，手动构建读取 `pubspec.yaml`。`--build-number` 为基础构建号加 `GITHUB_RUN_NUMBER`，例如基础值为 500、运行序号为 12 时传入 512。

## 安装

从 [App 发布页](https://github.com/rdrive-app/rdrive-app/releases) 下载与手机架构匹配的 ARM64 APK。将下方文件名替换为实际下载的文件名：

```bash
adb install -r rdrive-vX.Y.Z-android-arm64.apk
```

也可以把 APK 复制到手机后手动安装。

## 相关页面

- [App 端功能总览](/app/)
- [相册备份与后台同步](/app/photo-backup)
- [部署指南](/guide/deploy)
