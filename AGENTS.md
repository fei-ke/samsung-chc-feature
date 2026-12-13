# Samsung CHC Feature 开发指南

## 模块内容

- 模块 ID：`samsung-chc-feature`
- 三星网络定位：`system/priv-app/CLocationService/CLocationService.apk`
- 权限配置：`system/etc/permissions/privapp-permissions-com.sec.clocationservice.xml`
- 相册插件：`system/priv-app/SamsungGalleryPlugins/SamsungGalleryPlugins.apk`

CLocationService 内置百度、高德、腾讯网络定位引擎。

## 打包

打包需要 Node.js 22、npm、Rust 1.93 或以上版本的 Android ARM64 target 和 Android NDK。脚本从 Android SDK 查找 NDK，也可用 `ANDROID_NDK_HOME` 指定路径。

```sh
rustup target add aarch64-linux-android
./build.sh
```

## WebUI 行为约定

安装模块并重启后，在 KernelSU 管理器中打开模块 WebUI，或使用支持 KernelSU 接口的独立管理器（如 KsuWebUIStandalone）。所有页面资源都随包提供，无需联网或常驻服务。管理器未提供应用名称或图标时，页面会回退到内置名称、包名和占位图标。

- 首页开关立即保存。点应用可编辑用途（可选的 `description`）、进程范围、系统属性、CSC 特性、FloatingFeature 特性和 Build 属性。详情页需点「保存」。有未保存的修改时，返回或取消会先询问是否放弃。
- 在支持 WebView 历史导航的管理器中，系统返回键和侧滑返回会优先关闭弹窗，再逐级返回。保存成功会回到首页，首页返回可退出 WebUI。
- 「添加应用」可按名称或包名搜索当前用户的已安装应用，也可输入包名。需要至少一个有效覆盖项才会产生实际效果。删除配置不会卸载应用。
- 「公共配置」管理顶层带锚点的字符串键值表。应用中选择公共引用后可单独覆盖某个键。修改公共表会影响所有引用方。整套模板、多来源合并以及删除公共块请使用 YAML 编辑器。可视化编辑会重新排版 YAML，建议复杂配置先自行留存副本。
- 保存时校验配置和 128 KiB 大小上限。若磁盘文件已变更，请先保留自己的编辑，再从首页重新加载。每次成功替换有效配置前，会在同目录保留一份 `config.yml.bak`，可在「恢复上次备份」中预览并确认恢复。首次保存前可能没有备份。
- 重新启动目标进程后生效。强制停止仅针对当前 Android 用户，需要单独确认。首页的启用数来自配置，不代表 Hook 已在运行。网络定位和相册 APK 挂载不受这些开关影响。

### WebUI 开发和验证

`./build.sh` 会安装锁定的前端依赖、运行配置测试并将构建结果放入 ZIP 的 `webroot/`。独立的 ARM64 工具 `chc-config` 复用模块解析器，负责固定路径下的读写和备份。浏览器测试使用模拟的管理器接口，不操作手机。

```sh
cargo test --locked --manifest-path zygisk-module/Cargo.toml --bin chc-config
cd webui
npm ci
npm test
npm run build
npx playwright install chromium
npm run test:browser
```

## 进程级 CSC、FloatingFeature 和属性覆盖

随包默认配置见 [config.yml](config.yml)，安装和迁移逻辑见 [customize.sh](customize.sh)。

在模块管理器中安装 ZIP，启用兼容 Zygisk V4 的注入环境并重启。使用 root 权限编辑 `/data/adb/samsung-chc-feature/config.yml`。首次安装使用随包默认配置，从旧版直接升级时会迁移当前模块目录中的配置。已有独立配置会在升级、卸载和重装后保留。

旧配置中的 `csc` 和其他未知字段会被忽略。要覆盖 CSC，请在 `csc_features` 中填写对应的键和值。

```yaml
spoof:
  com.example.app:
    enabled: true
    process: [com.example.app, "com.example.app:remote"]
    csc_features:
      CscFeature_Calendar_EnableLocalHolidayDisplay: "CHINA"
    floating_features:
      SEC_FLOATING_FEATURE_CONTEXTSERVICE_ENABLE_SURVEY_MODE: "false"
    properties:
      example.property: "example value"
    build:
      BRAND: "example"
```

`spoof` 下的键是包名。应用进程不按 UID 筛选，按应用数据目录识别包名，跳过子 Zygote 和无法识别包名的进程。修改后冷启动目标应用生效。

- `enabled` 默认为 `true`。设为 `false` 时，模块跳过该应用的所有进程，保留原有配置。请使用不带引号的布尔值。
- 开启后，省略 `process` 时匹配该包的所有可匹配进程，也可逐个列出完整进程名。显式空列表 `process: []` 仍会跳过该包。
- 配置 `csc_features` 后，模块基于当前原厂表生成完整的 CSC 文件，三星原生 `SemCscFeature` 加载并解析整张表。
- `properties` 和 `build` 均为可选映射，可独立使用。前者覆盖经过 `SystemProperties.native_get(String, String)` 的精确键，后者设置 `android.os.Build` 的指定静态字符串字段。
- `properties`、`build`、`csc_features`、`floating_features` 的键和值都必须是 YAML 字符串。`CHC` 这样的普通文本可以直接写。表示布尔值、数字或空值的文本要加引号，例如 `"true"`、`"123"`、`"0x10"`、`"null"` 或 `"~"`。空字符串写成 `""`，空映射写成 `{}`。升级旧配置时也要检查这些字段，类型错误会导致整份配置加载失败。
- `mdc.system.path` 由模块在成功生成 CSC 表后覆盖。启用 CSC 时，同一条配置也须保留 `mdc.unified` 和 `mdc.omc.update_version` 的原值。`ro.csc.country_code` 和 `ro.csc.countryiso_code` 可与 CSC 覆盖同时配置。

### 系统进程

系统设置等应用按实际包名配置。保留键 `android` 仅匹配 Zygisk 的 server 回调，进程名为 `system_server`。省略 `process` 或填写 `process: [system_server]`，其余筛选规则与应用一致。支持全部四种覆盖。框架的 CSC 表写入 `/data/system/samsung-chc-feature/csc-generated/cscfeature.xml`，写入失败保留原厂路径。其他同 UID 应用不会继承此配置。

WebUI 可搜索「Android 系统框架」或 `system_server`。修改、禁用或删除框架配置后需重启手机，WebUI 不对框架执行强制停止。错误配置可能导致系统无法启动。真机验证时检查框架与系统设置的进程日志、生成路径及未配置键，确认全局属性不变。

### 复用应用配置

用 `&名称` 定义公共配置，用 `*名称` 引用整块内容。需要增补或覆盖个别键时，在应用配置或它的 `properties`、`build`、`csc_features`、`floating_features` 中写 `<<: *名称`。

```yaml
chc_properties: &chc
  ro.csc.country_code: China
  ro.csc.countryiso_code: CN
chc_app: &chc_app
  properties: *chc

spoof:
  com.sec.android.app.camera: *chc_app
  com.samsung.android.calendar:
    <<: *chc_app
    csc_features:
      CscFeature_Calendar_EnableLocalHolidayDisplay: "CHINA"
    properties:
      <<: *chc
      ro.csc.sales_code: CHC
```

合并只作用于当前层，本层显式填写的键优先。例子中日历定义了自己的 `properties`，因此在这一层再次引用 `*chc` 来保留两个国家属性。多个来源可以写成 `<<: [*a, *b]`，同名键优先取靠前的来源。

合并来源须为映射。如果公共块 `b` 自身通过 `<<: *a` 继承，再写 `<<: *b` 时，当前版本的 `serde_yaml` 可能漏掉 `a` 中的键。请把 `a`、`b` 定义成独立映射，在使用处写 `<<: [*b, *a]`。

### FloatingFeature 覆盖

`floating_features` 可独立使用。省略或填写 `{}` 时不访问三星单例。命中进程完成 specialize 后，模块在刷新 CSC 前通过 JNI 向 `SemFloatingFeature.getInstance().mFeatureList` 写入指定键，保留其他原值。三星原生 getter 负责解析布尔、整数和字符串。系统 XML 不变。已在 Zygote 或覆盖前缓存到其他类的值不会更新，直接读取 XML 的代码也不受影响。

真机验证时分别在目标进程和对照进程查询原有键、新增键和未配置键。单独启用和搭配 CSC、系统属性、Build 各测一次，再关闭配置并冷启动检查原值。

### 自动生成 CSC 表

```yaml
spoof:
  com.samsung.android.calendar:
    csc_features:
      CscFeature_Calendar_EnableLocalHolidayDisplay: "CHINA"
```

冷启动时，目标应用进程完成 specialize 后，以自身权限读取原厂 `mdc.system.path` 目录下的 `cscfeature.xml`。模块支持 UTF-8 明文表和三星 One UI 的旋转、异或加 gzip 编码，可替换现有键或添加键。应用进程把完整表原子写入 `files/csc-generated/cscfeature.xml`，再用三星原生加载器刷新。每次启动都重新根据原厂表和配置生成；空映射、读取、解码、合并或写入失败时，本次启动使用原厂表。

同进程内通过此 Hook 查询 `mdc.system.path` 的其他代码也会看到生成目录。运行中的进程仍由三星按 `mdc.omc.update_version` 判断是否重载，修改配置后应冷启动目标进程。

### 真机验证

1. 冷启动目标应用和对照应用，记录原厂 `mdc.system.path` 和三星原生 CSC 查询值。
2. 只为目标应用配置一个 `csc_features` 键并冷启动。确认目标应用返回生成目录和修改值，对照应用仍返回原厂目录和原值。检查 shell 的全局属性及两边未配置的属性。
3. 临时填入无效的 CSC 键并冷启动目标应用，确认生成失败回退到原厂路径。恢复有效键后冷启动，确认覆盖恢复。
