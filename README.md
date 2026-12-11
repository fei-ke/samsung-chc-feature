# Samsung CHC Feature

将国行三星部分特性封装为 Magisk 模块。

## 内容

- 模块 ID：`samsung-chc-feature`
- 三星网络定位：`system/priv-app/CLocationService/CLocationService.apk`
- 权限配置：`system/etc/permissions/privapp-permissions-com.sec.clocationservice.xml`
- 相册插件：`system/priv-app/SamsungGalleryPlugins/SamsungGalleryPlugins.apk`

CLocationService 内置百度、高德、腾讯网络定位引擎。

## 打包

打包需要 Rust 的 Android ARM64 target 和 Android NDK。脚本从 Android SDK 查找 NDK，也可用 `ANDROID_NDK_HOME` 指定路径。

```sh
rustup target add aarch64-linux-android
./build.sh
```

## 进程级 CSC 和属性覆盖

在模块管理器中安装 ZIP，启用兼容 Zygisk V4 的注入环境并重启。使用 root 权限编辑 `/data/adb/samsung-chc-feature/config.yml`。首次安装使用随包默认配置，从旧版直接升级时会迁移当前模块目录中的配置。已有独立配置会在升级、卸载和重装后保留。

旧配置中的 `csc` 和其他未知字段会被忽略。要覆盖 CSC，请在 `csc_features` 中填写对应的键和值。

```yaml
spoof:
  com.example.app:
    enabled: true
    process: [com.example.app, "com.example.app:remote"]
    csc_features:
      CscFeature_Calendar_EnableLocalHolidayDisplay: "CHINA"
    properties:
      example.property: "example value"
    build:
      BRAND: "example"
```

`spoof` 下的键是包名。修改配置后，强制停止并重新打开目标应用即可生效。

- `enabled` 默认为 `true`。设为 `false` 时，模块跳过该应用的所有进程，保留原有配置。请使用不带引号的布尔值。
- 开启后，省略 `process` 时匹配该包的所有普通应用进程，也可逐个列出完整进程名。显式空列表 `process: []` 仍会跳过该包。

- 配置 `csc_features` 后，模块基于当前原厂表生成完整的 CSC 文件，三星原生 `SemCscFeature` 加载并解析整张表。
- `properties` 和 `build` 均为可选映射，可独立使用。前者覆盖经过 `SystemProperties.native_get(String, String)` 的精确键，后者设置 `android.os.Build` 的指定静态字符串字段。
- `properties`、`build`、`csc_features` 的键和值都必须是 YAML 字符串。`CHC` 这样的普通文本可以直接写。表示布尔值、数字或空值的文本要加引号，例如 `"true"`、`"123"`、`"0x10"`、`"null"` 或 `"~"`。空字符串写成 `""`，空映射写成 `{}`。升级旧配置时也要检查这些字段，类型错误会导致整份配置加载失败。
- `mdc.system.path` 由模块在成功生成 CSC 表后覆盖。启用 CSC 时，同一条配置也须保留 `mdc.unified` 和 `mdc.omc.update_version` 的原值。`ro.csc.country_code` 和 `ro.csc.countryiso_code` 可与 CSC 覆盖同时配置。

### 复用应用配置

用 `&名称` 定义公共配置，用 `*名称` 引用整块内容。需要增补或覆盖个别键时，在应用配置或它的 `properties`、`build`、`csc_features` 中写 `<<: *名称`。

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
