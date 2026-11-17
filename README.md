# Samsung CHC Feature

将国行三星部分特性封装为 Magisk 模块。

## 内容

- 模块 ID：`samsung-chc-feature`
- 三星网络定位：`system/priv-app/CLocationService/CLocationService.apk`
- 权限配置：`system/etc/permissions/privapp-permissions-com.sec.clocationservice.xml`
- 相册插件：`system/priv-app/SamsungGalleryPlugins/SamsungGalleryPlugins.apk`

CLocationService 内置百度、高德、腾讯网络定位引擎。

## 打包

```sh
./build.sh
```
