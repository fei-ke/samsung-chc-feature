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

## 全局覆盖

可选的顶层 `global` 与 `spoof` 并列，共用同一份 YAML、公共引用和字符串规则。只配置全局时可省略 `spoof`。省略 `global` 或设为 `enabled: false` 不应用全局覆盖。手写 `global` 时省略 `enabled` 默认开启，WebUI 新建时开关默认关闭。全局忽略未知字段，包括 Build 和进程筛选。CSC 和 FloatingFeature 键名使用合法 XML 元素名，无固定前缀。修改后重启手机。

```yaml
global:
  enabled: true
  properties:
    ro.otch.support.entrance: "true"
  floating_features:
    SEC_FLOATING_FEATURE_COMMON_SUPPORT_BIXBY_TOUCH: "TRUE"
  csc_features:
    CscFeature_Calendar_EnableLocalHolidayDisplay: "CHINA"
spoof: {}
```

`post-fs-data.sh` 先清理上次生成的两份文件，再调用 `chc-config apply-global`。启动日志标签为 `SamsungChcGlobal`。在 Zygote 预加载前处理以下配置，不依赖 Zygisk。

- `floating_features` 读取 `/system/etc/floating_feature.xml`，合并后写入模块的 `system/etc/floating_feature.xml`，由模块管理器挂载。KernelSU 需要可用的挂载元模块。
- `csc_features` 读取当前 `mdc.system.path` 下的 `cscfeature.xml`，支持三星编码和 UTF-8 XML，解码合并后通过单文件 bind mount 覆盖原路径。仅 `mdc.unified=true` 时优先选择与 `ro.csc.countryiso_code` 匹配的所有 FeatureSet，否则或未命中时使用全部默认组。两者都没有时跳过该文件。明文可含 BOM、前导空白或省略 XML 声明，输出首行保留或补齐声明。
- `properties` 逐项调用 `resetprop -n` 并回读，不写持久属性存储。文件路径和区域按应用这些属性前的系统值选择。后续其他启动脚本仍可能改写属性。

原厂重复键全部替换，每组缺少的键各追加一次，每个新增节点独占一行。文件先校验再原子发布。保存时检查类型和键值，开机时跳过无效全局条目并记录日志。全局和应用配置分别解析，YAML 语法错误仍会影响两者。全局配置决定开机初始值，进程级配置可覆盖后续查询，无法刷新已缓存的静态常量。不要手工维护模块内的生成文件。

验证时在重启后核对启动日志、PID 1 挂载、属性及普通应用 getter。关闭配置后重启，应恢复原厂值。可将设备文件复制到同一目录，用 `CHC_FIXTURES=/path/to/dir cargo test --locked --manifest-path zygisk-module/Cargo.toml --bin chc-config -- --include-ignored` 测试真实文件合并。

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
- `csc_features` 和 `floating_features` 可单独或同时配置。省略或填写 `{}` 时跳过对应的表。
- `properties` 和 `build` 均为可选映射，可独立使用。前者覆盖经过 `SystemProperties.native_get(String, String)` 的精确键，后者设置 `android.os.Build` 的指定静态字符串字段。
- `properties`、`build`、`csc_features`、`floating_features` 的键和值都必须是 YAML 字符串。`CHC` 这样的普通文本可以直接写。表示布尔值、数字或空值的文本要加引号，例如 `"true"`、`"123"`、`"0x10"`、`"null"` 或 `"~"`。空字符串写成 `""`，空映射写成 `{}`。升级旧配置时也要检查这些字段，应用配置类型错误会导致进程级配置加载失败。
- 进程级覆盖不会自动修改 `mdc.system.path`。`properties` 中显式指定的 `mdc.*` 属性按普通属性处理，可能影响三星原厂表的加载或重载。

### 系统进程

系统设置等应用按实际包名配置。保留键 `android` 仅匹配 Zygisk 的 server 回调，进程名为 `system_server`。省略 `process` 或填写 `process: [system_server]`，其余筛选规则与应用一致。支持全部四种覆盖。其他同 UID 应用不会继承此配置。

WebUI 可搜索「Android 系统框架」或 `system_server`。修改、禁用或删除框架配置后需重启手机，WebUI 不对框架执行强制停止。错误配置可能导致系统无法启动。真机验证时检查框架与系统设置的回读日志及未配置键，确认全局属性不变。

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

### CSC 和 FloatingFeature 内存覆盖

目标进程完成 specialize 后，模块依次处理 `SemFloatingFeature` 和 `SemCscFeature`。通过 JNI 取得单例，将指定字符串键值写入各自的 `mFeatureList`，保留未配置键。写入前先调用一次 CSC 原生 getter，让三星自行检查当前版本。写入后用原生 `getString` 逐项回读，日志标签为 `SamsungCscZygisk`。只有配置了系统属性才需要安装 SystemProperties Hook。

进程级覆盖不生成 CSC 文件，也不清理旧版本的应用私有文件。字符串原样写入，包含空字符串和首尾空格。三星按 `mdc.omc.update_version` 重载 CSC 时可能清空覆盖，模块不自动补写，冷启动目标进程即可重新应用。其他类已缓存的值及直接读取 XML 的代码不受影响。

### 真机验证

1. 在目标和对照进程记录原厂 `mdc.system.path`、日历假期、S Pen 翻译及未配置的相机防频闪值。
2. 分别测试 CSC、FloatingFeature 和两者同时启用。通过原生 getter 检查已有键、新增键、布尔和整数值，对照进程和未配置键应保持原值。未显式配置路径时确认原厂路径不变。
3. 关闭配置并冷启动目标进程，确认恢复原值。测试框架需重启手机。
