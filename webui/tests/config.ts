import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  parse,
  serialize,
  section,
  setEnabled,
  editApp,
  editGlobal,
  editShared,
  checkSize,
} from "../src/config";
const source = readFileSync("../config.yml", "utf8");
const id = "com.sec.android.app.camera";
test("toggles retain comments, aliases and sibling apps", () => {
  const m = parse(source);
  setEnabled(m, id, false);
  const text = serialize(m);
  assert.match(text, /# 样例/);
  assert.match(text, /properties: \*chc/);
  assert.equal(parse(text).apps[id].enabled, false);
  assert.equal(
    parse(text).apps["com.sec.android.daemonapp"].enabled,
    undefined,
  );
});
test("override one shared value and update the rest", () => {
  const m = parse(source);
  editApp(m, id, true, "测试", [id], {
    properties: { ref: "chc", rows: [["ro.csc.sales_code", "123"]] },
    build: { ref: "", rows: [["MODEL", "false"]] },
    csc_features: section(m, id, "csc_features"),
    floating_features: { ref: "chc", rows: [["flag", "true"]] },
  });
  const out = serialize(m);
  assert.match(out, /<<: \*chc/);
  const n = parse(out);
  assert.deepEqual(section(n, id, "properties").rows, [
    ["ro.csc.sales_code", "123"],
  ]);
  editShared(n, "chc_properties", [
    ["ro.csc.sales_code", "CHC"],
    ["test", "true"],
  ]);
  const app = parse(serialize(n)).apps[id];
  assert.equal(app.properties!.test, "true");
  assert.equal(app.properties!["ro.csc.sales_code"], "123");
  assert.equal(app.build!.MODEL, "false");
  assert.equal(app.floating_features!.flag, "true");
  assert.equal(app.floating_features!.test, "true");
});
test("direct app aliases stay linked", () => {
  const m = parse(
    "template: &a {enabled: true, build: {MODEL: demo}}\nspoof: {a: *a, b: *a}",
  );
  setEnabled(m, "a", false);
  const { apps } = parse(serialize(m));
  assert.equal(apps.b.enabled, true);
  assert.equal(apps.a.enabled, false);
  assert.equal(apps.a.build!.MODEL, "demo");
});
test("new shared block, custom processes and deletion", () => {
  const m = parse("spoof: {}");
  editShared(m, "base", [["x", "001"]], "base");
  const n = parse(serialize(m));
  editApp(n, id, true, "", [], {
    properties: { ref: "base", rows: [] },
    build: { ref: "", rows: [] },
    floating_features: { ref: "", rows: [] },
    csc_features: { ref: "", rows: [] },
  });
  const x = parse(serialize(n));
  assert.equal(x.apps[id].properties!.x, "001");
  assert.deepEqual(x.apps[id].process, []);
  x.doc.deleteIn(["spoof", id]);
  assert.deepEqual(parse(serialize(x)).apps, {});
});
test("reject invalid or oversized input", () => {
  assert.throws(() => checkSize("中".repeat(50000)));
  for (const value of [
    'enabled: "false"',
    "properties: {prop: true}",
    "floating_features: {flag: false}",
    "process: app",
    "csc_features: {CscFeature_Test: 123}",
  ])
    assert.throws(() => parse("spoof: {app: {" + value + "}}"));
});
test("avoid replacing aliases from multi-source merges", () => {
  const m = parse(
    "a: &a {x: first}\nb: &b {y: second}\nspoof: {app: {properties: {<<: [*a,*b]}}}",
  );
  assert.throws(
    () =>
      editApp(m, "app", true, "", null, {
        properties: { ref: "", rows: [] },
        build: { ref: "", rows: [] },
        floating_features: { ref: "", rows: [] },
        csc_features: { ref: "", rows: [] },
      }),
    /多来源/,
  );
  assert.throws(() => editShared(m, "other", [], "a"));
});

test("CSC preserves explicit mdc properties and string values", () => {
  const m = parse(`spoof:
  app:
    properties:
      mdc.system.path: /example
      mdc.unified: "true"
      mdc.omc.update_version: "1"
    csc_features: {CscFeature_Test: "false"}`);
  const app = parse(serialize(m)).apps.app;
  assert.equal(app.properties!["mdc.system.path"], "/example");
  assert.equal(app.properties!["mdc.unified"], "true");
  assert.equal(app.properties!["mdc.omc.update_version"], "1");
  assert.equal(app.csc_features!.CscFeature_Test, "false");
});

test("global changes preserve shared anchors and per-app overrides", () => {
  const m = parse(`base: &chc
  ro.csc.countryiso_code: CN
  ro.csc.sales_code: CHC
spoof:
  ${id}:
    properties: *chc
`);
  editGlobal(m, true, {
    properties: { ref: "chc", rows: [["ro.csc.sales_code", "TEST"]] },
    floating_features: {
      ref: "",
      rows: [["SEC_FLOATING_FEATURE_TEST", "TRUE"]],
    },
    csc_features: { ref: "", rows: [["CscFeature_Test", "001"]] },
    build: { ref: "", rows: [] },
  });
  const n = parse(serialize(m));
  assert.equal(n.global?.properties?.["ro.csc.sales_code"], "TEST");
  assert.equal(n.global?.properties?.["ro.csc.countryiso_code"], "CN");
  assert.equal(n.global?.csc_features?.CscFeature_Test, "001");
  assert.equal(n.global?.floating_features?.SEC_FLOATING_FEATURE_TEST, "TRUE");
  assert.equal(section(n, null, "properties").ref, "chc");
  assert.deepEqual(n.apps, m.apps);
  assert.equal(n.apps[id].properties?.["ro.csc.sales_code"], "CHC");
});
test("global still rejects invalid names and types", () => {
  for (const item of [
    "enabled: 1",
    "properties: {--file: x}",
    "csc_features: {'a b': yes}",
    "floating_features: {SEC_FLOATING_FEATURE_TEST: true}",
  ])
    assert.throws(() => parse("global: {" + item + "}\nspoof: {}"));
});

test("global only accepts XML names, preserves unknown fields and allows the first app", () => {
  const m = parse(
    "global: {custom: 3, csc_features: {测试.键: x}, floating_features: {a-b: y}}",
  );
  assert.deepEqual(m.apps, {});
  editGlobal(m, true, {
    properties: section(m, null, "properties"),
    csc_features: section(m, null, "csc_features"),
    floating_features: section(m, null, "floating_features"),
    build: { ref: "", rows: [] },
  });
  setEnabled(m, id, false);
  const result = parse(serialize(m));
  assert.equal(result.doc.getIn(["global", "custom"]), 3);
  assert.equal(result.global?.csc_features?.["测试.键"], "x");
  assert.equal(result.global?.floating_features?.["a-b"], "y");
  assert.equal(result.apps[id].enabled, false);
});
