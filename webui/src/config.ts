import { isAlias, isMap, parseDocument, YAMLMap, visit } from "yaml";
export const fields = {
  properties: "系统属性",
  csc_features: "CSC 特性",
  floating_features: "FloatingFeature 特性",
  build: "Build 属性",
};
export type Field = keyof typeof fields;
export type Values = Record<string, string>;
export type App = Partial<Record<Field, Values>> & {
  enabled?: boolean;
  process?: string[] | null;
  description?: string;
};
export type Shared = { name: string; key: string; values: Values };
export type Section = { ref: string; rows: string[][] };
export const validPackage = (id: string) =>
  /^[a-zA-Z][a-zA-Z0-9_]*(\.[a-zA-Z][a-zA-Z0-9_]*)*$/.test(id);
export function checkSize(text: string) {
  if (new TextEncoder().encode(text).length > 131072)
    throw Error("配置超过 128 KiB");
  if (text.includes("\0")) throw Error("配置包含无效字符");
}
function mapping(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}
function strings(value: unknown): value is Values {
  return (
    mapping(value) && Object.values(value).every((v) => typeof v === "string")
  );
}
export function parse(text: string) {
  checkSize(text);
  const doc = parseDocument(text, { merge: false });
  if (doc.errors.length) throw doc.errors[0];
  const data = parseDocument(text, { merge: true }).toJS({
    maxAliasCount: 500,
  });
  if (!isMap(doc.get("spoof")) || !mapping(data?.spoof))
    throw Error("需要 spoof 应用映射");
  const apps = data.spoof as Record<string, App>;
  for (const [id, a] of Object.entries(apps)) {
    if (!mapping(a)) throw Error(id + " 应为应用配置");
    if (a.enabled !== undefined && typeof a.enabled !== "boolean")
      throw Error(id + " 的 enabled 必须为布尔值");
    if (
      a.process != null &&
      (!Array.isArray(a.process) ||
        a.process.some((v) => typeof v !== "string"))
    )
      throw Error(id + " 的 process 应为进程名列表");
    for (const key of Object.keys(fields) as Field[]) {
      if (
        a[key] !== undefined &&
        !(key === "csc_features" && a[key] === null) &&
        !strings(a[key])
      )
        throw Error(
          id + " 的 " + key + " 键值须为字符串，请为数字和布尔文本加引号",
        );
    }
    const props = a.properties ?? {};
    if (
      "mdc.system.path" in props ||
      (a.csc_features &&
        ("mdc.unified" in props || "mdc.omc.update_version" in props))
    )
      throw Error(id + " 的 mdc 属性与 CSC 规则冲突");
  }
  const shared: Shared[] = [];
  for (const key of Object.keys(data)) {
    const node = doc.get(key);
    if (key !== "spoof" && isMap(node) && node.anchor && strings(data[key]))
      shared.push({ name: node.anchor, key, values: data[key] });
  }
  return { doc, apps, shared };
}
export type Model = ReturnType<typeof parse>;
export function section(m: Model, id: string, key: Field): Section {
  const node = m.doc.getIn(["spoof", id, key]);
  const alias = isMap(node) ? node.get("<<") : node;
  const ref =
    isAlias(alias) && m.shared.some((s) => s.name === alias.source)
      ? alias.source
      : "";
  const entries = Object.entries(m.apps[id]?.[key] ?? {});
  return {
    ref,
    rows: ref ? entries.filter(([k]) => isMap(node) && node.has(k)) : entries,
  };
}
function writable(m: Model, id: string) {
  const path = ["spoof", id];
  const node = m.doc.getIn(path);
  if (isAlias(node)) m.doc.setIn(path, m.doc.createNode({ "<<": node }));
  else if (isMap(node) && node.anchor)
    throw Error("此应用本身是公共锚点，请在 YAML 中编辑");
  else if (!node) m.doc.setIn(path, m.doc.createNode({}));
  else if (!isMap(node)) throw Error("请在 YAML 中编辑此应用");
  return m.doc.getIn(path) as YAMLMap;
}
export function setEnabled(m: Model, id: string, on: boolean) {
  writable(m, id).set("enabled", on);
}
function values(rows: string[][]) {
  const pairs = new Map<string, string>();
  for (const [key, val] of rows) {
    if (!key.trim() || pairs.has(key)) throw Error("请检查空键或重复键 " + key);
    pairs.set(key, val);
  }
  return pairs;
}
function syncMap(map: YAMLMap, rows: string[][]) {
  const next = values(rows);
  for (const pair of [...map.items]) {
    const key = String(pair.key);
    if (key !== "<<" && !next.has(key)) map.delete(key);
  }
  for (const [key, val] of next) {
    if (key === "<<") throw Error("请通过公共配置设置引用");
    if (map.get(key) !== val) map.set(key, val);
  }
}
export function editShared(
  m: Model,
  key: string,
  rows: string[][],
  name?: string,
) {
  if (name) {
    let duplicate = false;
    visit(m.doc, {
      Node(_, node) {
        if ("anchor" in node && node.anchor === name) duplicate = true;
      },
    });
    if (!/^[A-Za-z_][\w-]*$/.test(name) || m.doc.has(key) || duplicate)
      throw Error("请使用唯一的英文名称");
    const node = new YAMLMap();
    syncMap(node, rows);
    node.anchor = name;
    const root = m.doc.contents as YAMLMap;
    root.set(key, node);
    root.items.unshift(root.items.pop()!);
  } else {
    const node = m.doc.get(key);
    if (!isMap(node) || node.has("<<")) throw Error("嵌套合并请在 YAML 中编辑");
    syncMap(node, rows);
  }
}
export function editApp(
  m: Model,
  id: string,
  enabled: boolean,
  desc: string,
  process: string[] | null,
  sections: Record<Field, Section>,
) {
  const old = m.apps[id] ?? {};
  const app = writable(m, id);
  if ((old.enabled ?? true) !== enabled) app.set("enabled", enabled);
  if ((typeof old.description === "string" ? old.description : "") !== desc)
    app.set("description", desc);
  if (JSON.stringify(old.process ?? null) !== JSON.stringify(process)) {
    if (process === null && !app.has("<<")) app.delete("process");
    else app.set("process", m.doc.createNode(process));
  }
  for (const key of Object.keys(fields) as Field[]) {
    const data = sections[key];
    if (JSON.stringify(section(m, id, key)) === JSON.stringify(data)) continue;
    const prev = app.get(key);
    if (isMap(prev) && prev.anchor)
      throw Error("此字段是公共锚点，请在 YAML 中编辑");
    if (isMap(prev) && prev.has("<<") && !section(m, id, key).ref)
      throw Error("多来源合并请在 YAML 中编辑，避免丢失引用");
    const node = isMap(prev) ? prev : new YAMLMap();
    if (data.ref) {
      const shared = m.shared.find((v) => v.name === data.ref)!;
      const alias = m.doc.createAlias(m.doc.get(shared.key) as YAMLMap);
      if (!data.rows.length) {
        app.set(key, alias);
        continue;
      }
      node.set("<<", alias);
    } else node.delete("<<");
    syncMap(node, data.rows);
    if (!node.items.length && !app.has("<<")) app.delete(key);
    else app.set(key, node);
  }
}
export function serialize(m: Model) {
  const text = m.doc.toString({ lineWidth: 0 });
  parse(text);
  return text;
}
