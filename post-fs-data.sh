#!/system/bin/sh
MODDIR=${0%/*}
# Remove last boot's generated files even if this boot's config or binary is broken.
rm -f "$MODDIR/system/etc/floating_feature.xml" "$MODDIR/global-cscfeature.xml" || exit 1
output=$("$MODDIR/chc-config" apply-global 2>&1)
status=$?
if [ "$status" != 0 ]; then
  /system/bin/log -p e -t SamsungChcGlobal "$output"
else
  /system/bin/log -p i -t SamsungChcGlobal "$output"
fi
exit "$status"
