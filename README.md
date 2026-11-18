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

在模块管理器中安装 ZIP，启用兼容 Zygisk V4 的注入环境并重启。编辑模块目录中的 `config.yml`，通常为 `/data/adb/modules/samsung-chc-feature/config.yml`。ZIP 内的配置是空白模板，升级前先备份设备上的配置。

```yaml
spoof:
  com.example.app:
    process: [com.example.app, "com.example.app:remote"]
    csc: true
    properties:
      example.property: "example value"
    build:
      BRAND: "example"
```

`spoof` 下的键是包名。省略 `process` 时匹配该包的所有普通应用进程；也可逐个列出完整进程名。显式空列表跳过该包。配置更新后，使用强制停止和重新启动来创建新进程。

- `csc: true` 时，读取该应用数据目录下的 `files/csc-override/cscfeature.xml`。三星原生 `SemCscFeature` 加载并解析整张表。
- `properties` 和 `build` 均为可选映射，可独立使用。前者覆盖经过 `SystemProperties.native_get(String, String)` 的精确键，后者设置 `android.os.Build` 的指定静态字符串字段。建议给值加引号。
- `mdc.system.path` 由 `csc` 控制。启用 CSC 时，同一条配置也须保留 `mdc.unified` 和 `mdc.omc.update_version` 的原值。`ro.csc.country_code` 和 `ro.csc.countryiso_code` 可与 CSC 覆盖同时配置。

### 部署 CSC 表

以设备实际生效的原厂 CSC 表为底稿，必要时先将原厂编码文件解码为明文。自定义文件需要以 `<?xml` 开头、采用 UTF-8 并包含 `FeatureSet`。停止目标应用后，把文件置于应用的 `files/csc-override/`，保留应用数据目录的属主和 SELinux 标签。通过同目录临时文件和重命名发布。非调试应用通常需要借助设备管理员权限部署，并按其数据目录恢复文件标签。

对可调试应用，可直接用其身份部署：

```sh
pkg=com.example.app
adb shell am force-stop "$pkg"
adb shell -T "run-as $pkg sh -c 'umask 077; mkdir -p files/csc-override && cat > files/csc-override/.new && mv files/csc-override/.new files/csc-override/cscfeature.xml'" < cscfeature.xml
```

Hook 会在目标进程完成 specialize 后，按该进程的实际权限尝试打开并完整读取文件。配置错误、文件缺失、不可读、XML 无效或 `mdc.unified` 无法确认关闭时，使用原厂路径。部署成功后，同进程内经此 Hook 读取 `mdc.system.path` 的其他代码也会看到自定义目录。模块会在目标进程完成 specialize 后用三星原生加载方法刷新已缓存的 CSC 表。运行中的进程仍由三星按 `mdc.omc.update_version` 判断是否重载，修改文件后应冷启动目标进程。

### 真机验证

1. 用 `adb shell getprop` 重读 `mdc.system.path`、`mdc.unified` 和 `mdc.omc.update_version`。基于当前原厂 CSC 表只修改一个已有键。
2. 准备两个包名不同的诊断应用，各自在进程内记录 `SystemProperties.get(key, default)`、自定义文件实际打开结果，以及 `SemCscFeature.getInstance().getString(key)`。先冷启动记录原值，再只配置其中一个应用。
3. 向两个应用部署同样的自定义文件，冷启动后检查选中应用返回自定义目录和修改值，对照应用返回原厂目录和原值。检查未配置属性及 shell 的全局属性；如同时配置了额外测试属性，确认它只对选中的进程生效。
4. 在选中应用停止时逐次移走文件、去掉读取权限或换成无效 XML，每次冷启动确认 CSC 路径和查询都回到原值。
