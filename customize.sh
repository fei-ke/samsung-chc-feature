config_dir=/data/adb/samsung-chc-feature
config_file="$config_dir/config.yml"
legacy_file=/data/adb/modules/samsung-chc-feature/config.yml

mkdir -p "$config_dir" && chmod 0700 "$config_dir" || abort "无法创建配置目录"
if [ ! -f "$config_file" ]; then
  source_file="$MODPATH/config.yml"
  if [ -f "$legacy_file" ]; then
    source_file="$legacy_file"
  fi
  temp_file=$(mktemp "$config_dir/.config.XXXXXX") || abort "无法创建临时配置"
  if ! cat "$source_file" > "$temp_file" || ! chmod 0600 "$temp_file"; then
    rm -f "$temp_file"
    abort "无法复制配置"
  fi
  # Publish the complete copy without replacing an existing configuration.
  if ! ln "$temp_file" "$config_file" && [ ! -f "$config_file" ]; then
    rm -f "$temp_file"
    abort "无法保存配置"
  fi
  rm -f "$temp_file"
fi
set_perm "$MODPATH/chc-config" 0 0 0755
set_perm "$MODPATH/post-fs-data.sh" 0 0 0755
