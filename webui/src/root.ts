import { exec, pm, getPackagesInfo } from "kernelsu";
import { checkSize, validPackage } from "./config";
const helper = "/data/adb/modules/samsung-chc-feature/chc-config";
const dir = "/data/adb/samsung-chc-feature";
async function run(cmd: string) {
  const r = await exec(cmd);
  if (Number(r.errno) !== 0)
    throw Error(r.stderr?.trim() || "操作失败，请检查管理器的 Root 权限");
  return r.stdout;
}
export async function read(backup = false) {
  // Preserve trailing newlines even when the host trims stdout.
  const b64 = await run(
    "data=$(" +
      helper +
      " " +
      (backup ? "backup" : "read") +
      ' && printf .) || exit 1; printf %s "$data" | base64',
  );
  const raw = atob(b64.trim());
  if (!raw.endsWith(".")) throw Error("读取不完整");
  return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(
    Uint8Array.from(raw.slice(0, -1), (c) => c.charCodeAt(0)),
  );
}
export async function save(old: string, next: string) {
  checkSize(old);
  checkSize(next);
  const bytes = new TextEncoder().encode(old + "\0" + next);
  let binary = "";
  for (const b of bytes) binary += String.fromCharCode(b);
  const encoded = btoa(binary);
  // Shell arguments contain only base64 data, bounded below Android's argument limit.
  const path = (
    await run("umask 077; mktemp " + dir + "/.upload.XXXXXXXX")
  ).trim();
  if (
    !path.startsWith(dir + "/") ||
    !/^\.upload\.[a-zA-Z0-9]+$/.test(path.slice(dir.length + 1))
  )
    throw Error("临时路径异常");
  try {
    for (let i = 0; i < encoded.length; i += 32768)
      await run("printf %s '" + encoded.slice(i, i + 32768) + "' >> " + path);
    await run("base64 -d < " + path + " | " + helper + " save " + bytes.length);
  } finally {
    await run("rm -f " + path).catch(() => {});
  }
}
export async function stop(id: string) {
  if (id === "android") throw Error("Android 系统框架配置需重启手机生效");
  if (!validPackage(id)) throw Error("无效包名");
  await run("am force-stop --user current " + id);
}
export async function packages() {
  return (await run("pm list packages --user current"))
    .split(/\r?\n/)
    .map((v) => v.trim().replace(/^package:/, ""))
    .filter(validPackage);
}
export function labels(ids: string[]) {
  const names: Record<string, string> = {};
  for (let i = 0; i < ids.length; i += 80) {
    const batch = ids.slice(i, i + 80);
    const info = pm.support
      ? pm.getPackagesInfo(batch)
      : getPackagesInfo(batch);
    for (const row of info ?? [])
      if ("appLabel" in row && row.appLabel)
        names[row.packageName] = row.appLabel;
  }
  return names;
}
