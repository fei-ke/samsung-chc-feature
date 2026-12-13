<script setup lang="ts">
import { computed, ref, shallowRef, onMounted } from "vue";
import {
  Plus,
  ChevronRight,
  ChevronLeft,
  Braces,
  Layers,
  Globe,
  History,
  Search,
  RefreshCw,
  Check,
  Trash2,
  OctagonPause,
  Info,
} from "@lucide/vue";
import { useNavigation } from "./navigation";
import Rows from "./Rows.vue";
import AppIcon from "./AppIcon.vue";
import * as root from "./root";
import {
  parse,
  serialize,
  section,
  fields,
  editApp,
  editGlobal,
  globalFields,
  editShared,
  setEnabled,
  validPackage,
  type Field,
  type Model,
  type Section,
  type Shared,
} from "./config";
declare const __VERSION__: string;
const version = __VERSION__;
const titles = {
  home: "三星国行特性",
  app: "应用配置",
  global: "全局配置",
  picker: "添加应用",
  shared: "公共配置",
  group: "编辑公共配置",
  yaml: "YAML 编辑器",
  backup: "恢复备份",
};
type Page = keyof typeof titles;
const busy = ref(false),
  error = ref(""),
  notice = ref("");
const source = ref(""),
  raw = ref(""),
  loaded = ref(false);
const model = shallowRef<Model>(),
  names = ref<Record<string, string>>({}),
  installed = ref<string[]>([]),
  query = ref("");
const builtins: Record<string, string> = {
  "com.sec.android.daemonapp": "天气",
  "com.sec.android.app.camera": "相机",
  "com.samsung.android.calendar": "日历",
  "com.sec.android.gallery3d": "相册",
  "com.samsung.android.service.airviewdictionary": "悬浮翻译",
};
const mainProcess = (pkg: string) =>
  pkg === "android" ? "system_server" : pkg;
const label = (id: string) =>
  id === "android"
    ? "Android 系统框架"
    : Object.hasOwn(names.value, id)
      ? names.value[id]
      : Object.hasOwn(builtins, id)
        ? builtins[id]
        : id;
const id = ref(""),
  enabled = ref(true),
  desc = ref(""),
  mode = ref("all"),
  processes = ref("");
const sections = ref<Record<Field, Section>>({} as Record<Field, Section>);
const group = ref<Shared>(),
  groupName = ref(""),
  rows = ref<string[][]>([]);
const apps = computed(() => Object.entries(model.value?.apps ?? {}));
const active = computed(
  () =>
    apps.value.filter(([, a]) => a.enabled !== false && a.process?.length !== 0)
      .length,
);
const filtered = computed(() =>
  installed.value.filter(
    (k) =>
      !Object.hasOwn(model.value!.apps, k) &&
      (k + " " + label(k) + " " + mainProcess(k))
        .toLowerCase()
        .includes(query.value.trim().toLowerCase()),
  ),
);
const manual = computed(() => query.value.trim());
const changed = ref<string[]>([]);
const restartRequired = ref(false);
const globalChanged = ref(false);
function snapshot(current: Page) {
  switch (current) {
    case "global":
    case "app":
      return JSON.stringify([
        enabled.value,
        desc.value,
        mode.value,
        processes.value,
        sections.value,
      ]);
    case "group":
      return JSON.stringify([groupName.value, rows.value]);
    case "yaml":
      return raw.value;
    default:
      return "";
  }
}
const { page, dialog, moving, go, ask, accept, back, reset } =
  useNavigation<Page>("home", busy, snapshot, () => {
    error.value = "";
    notice.value = "";
  });
async function task(fn: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  notice.value = "";
  try {
    await fn();
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e);
    window.scrollTo(0, 0);
  } finally {
    busy.value = false;
  }
}
function load() {
  task(async () => {
    const text = await root.read();
    source.value = text;
    loaded.value = true;
    model.value = undefined;
    changed.value = [];
    model.value = parse(text);
    names.value = root.labels(Object.keys(model.value.apps));
    notice.value = "";
  });
}
onMounted(load);
function picker() {
  query.value = "";
  installed.value = [];
  go("picker");
  task(async () => {
    installed.value = [
      ...new Set(["android", ...(await root.packages())]),
    ].sort();
    names.value = { ...names.value, ...root.labels(installed.value) };
  });
}
function openApp(pkg: string) {
  const m = model.value!,
    a = m.apps[pkg] ?? {};
  id.value = pkg;
  enabled.value = a.enabled ?? true;
  desc.value = typeof a.description === "string" ? a.description : "";
  mode.value =
    a.process == null
      ? "all"
      : a.process.length === 1 && a.process[0] === mainProcess(pkg)
        ? "main"
        : "custom";
  processes.value = a.process?.join("\n") ?? "";
  for (const key of Object.keys(fields) as Field[])
    sections.value[key] = section(m, pkg, key);
  go("app");
}
function openGlobal() {
  const m = model.value!;
  enabled.value = m.global ? m.global.enabled !== false : false;
  for (const key of Object.keys(globalFields) as Field[])
    sections.value[key] = section(m, null, key);
  go("global");
}
function openGroup(s?: Shared) {
  group.value = s;
  groupName.value = s?.name ?? "";
  rows.value = Object.entries(s?.values ?? {});
  go("group");
}
function yaml(backup = false) {
  task(async () => {
    raw.value = backup ? await root.read(true) : source.value;
    go(backup ? "backup" : "yaml");
  });
}
function commit(change?: (m: Model) => void) {
  task(async () => {
    let next = raw.value;
    if (change) {
      const m = parse(source.value);
      change(m);
      next = serialize(m);
    }
    const updated = parse(next);
    const affectsGlobal =
      JSON.stringify(model.value?.global) !== JSON.stringify(updated.global);
    const before = model.value?.apps ?? {};
    const ids = new Set([...Object.keys(before), ...Object.keys(updated.apps)]);
    const affected = [...ids].filter(
      (k) =>
        validPackage(k) &&
        JSON.stringify(before[k]) !== JSON.stringify(updated.apps[k]),
    );
    if (next !== source.value) await root.save(source.value, next);
    source.value = next;
    model.value = updated;
    await reset();
    if (affectsGlobal) globalChanged.value = true;
    if (affected.includes("android")) restartRequired.value = true;
    changed.value = [
      ...new Set([
        ...changed.value,
        ...affected.filter((k) => k !== "android"),
      ]),
    ];
    notice.value = "配置已保存";
  });
}
function submit() {
  commit((m) => {
    if (page.value === "global") {
      editGlobal(m, enabled.value, sections.value);
    } else if (page.value === "group") {
      editShared(
        m,
        group.value?.key ?? groupName.value,
        rows.value,
        group.value ? undefined : groupName.value,
      );
    } else {
      const list =
        mode.value === "all"
          ? null
          : mode.value === "main"
            ? [mainProcess(id.value)]
            : processes.value
                .split("\n")
                .map((s) => s.trim())
                .filter(Boolean);
      editApp(m, id.value, enabled.value, desc.value, list, sections.value);
    }
  });
}
function remove() {
  ask(
    "删除「" + label(id.value) + "」的 Hook 配置？应用本身会保留。",
    "删除",
    () =>
      commit((m) => {
        m.doc.deleteIn(["spoof", id.value]);
      }),
  );
}
function stop(ids: string[]) {
  ask(
    "将强制停止 " + ids.map(label).join("、") + "。未保存的应用数据可能丢失。",
    "强制停止",
    () =>
      task(async () => {
        for (const pkg of ids) await root.stop(pkg);
        changed.value = changed.value.filter((k) => !ids.includes(k));
        notice.value = "已停止，请重新打开应用";
      }),
  );
}
function inherited(name: string) {
  return model.value?.shared.find((s) => s.name === name)?.values ?? {};
}
</script>
<template>
  <main :class="{ home: page === 'home' }">
    <header>
      <button
        v-if="page !== 'home'"
        class="icon"
        aria-label="返回"
        @click="back"
        :disabled="busy || moving || !!dialog"
      >
        <ChevronLeft />
      </button>
      <div class="grow">
        <h1>{{ page === "app" ? label(id) : titles[page] }}</h1>
        <small v-if="page === 'home'"
          >{{ version }} · Samsung CHC Feature</small
        >
        <small v-if="page === 'app'">{{ id }}</small>
      </div>
      <button
        v-if="page === 'home'"
        class="icon"
        aria-label="重新加载"
        :disabled="busy || moving || !!dialog"
        @click="load"
      >
        <RefreshCw :size="20" />
      </button>
    </header>
    <div v-if="error" class="banner danger" role="alert">{{ error }}</div>
    <div v-if="notice" class="banner" role="status">
      <Check :size="18" />{{ notice }}
    </div>
    <fieldset :disabled="busy || moving || !!dialog">
      <template v-if="page === 'home'">
        <template v-if="model">
          <section>
            <button class="line" @click="openGlobal">
              <Globe />
              <span class="grow"
                >全局配置<small>{{
                  globalChanged
                    ? "配置已修改，请重启手机生效"
                    : "影响所有应用和系统框架"
                }}</small></span
              >
              <small>{{
                model.global && model.global.enabled !== false
                  ? "已启用"
                  : "已关闭"
              }}</small><ChevronRight />
            </button>
          </section>
          <div v-if="restartRequired" class="panel prompt">
            Android 系统框架配置已修改，请重启手机生效。
          </div>
          <div v-if="changed.length" class="panel prompt">
            重新打开应用后生效
            <button @click="stop(changed)" class="accent">
              强制停止 ({{ changed.length }})
            </button>
          </div>
          <h2>
            应用配置 · 已启用 {{ active }} / {{ apps.length }}
            <button class="pill" @click="picker">
              <Plus :size="17" />添加应用
            </button>
          </h2>
          <section>
            <div class="line" v-for="[pkg, a] in apps" :key="pkg">
              <button class="grow app" @click="openApp(pkg)">
                <AppIcon :id="pkg" /><span class="grow"
                  >{{ label(pkg) }}
                  <small>{{
                    a.process?.length === 0
                      ? "无匹配进程"
                      : (typeof a.description === "string" && a.description) ||
                        [
                          a.properties && "系统属性",
                          a.csc_features && "CSC 特性",
                          a.floating_features && fields.floating_features,
                          a.build && "Build 属性",
                        ]
                          .filter(Boolean)
                          .join(" · ") ||
                        "未设置覆盖项"
                  }}</small></span
                >
              </button>
              <button
                role="switch"
                :aria-label="label(pkg)"
                :aria-checked="a.enabled !== false"
                @click="commit((m) => setEnabled(m, pkg, a.enabled === false))"
              ></button>
            </div>
            <button v-if="!apps.length" class="line accent" @click="picker">
              添加第一个应用
            </button>
          </section>
        </template>
        <template v-if="loaded">
          <h2>高级设置</h2>
          <section>
            <button v-if="model" class="line" @click="go('shared')">
              <Layers /><span class="grow">公共配置</span><ChevronRight />
            </button>
            <button class="line" @click="yaml()">
              <Braces /><span class="grow">YAML 配置编辑器</span
              ><ChevronRight />
            </button>
            <button class="line" @click="yaml(true)">
              <History /><span class="grow">恢复上次备份</span><ChevronRight />
            </button>
          </section>
          <p class="hint">
            <Info :size="16" />应用开关只控制目标进程的
            Hook。网络定位服务和相册插件由模块统一挂载。
          </p>
        </template>
      </template>
      <template v-if="page === 'picker'">
        <section>
          <label class="line"
            ><Search /><input
              v-model="query"
              placeholder="搜索应用名称或输入包名"
          /></label>
        </section>
        <p>选择应用或直接输入完整包名。</p>
        <section>
          <button
            v-if="
              manual.includes('.') &&
              validPackage(manual) &&
              !installed.includes(manual) &&
              !Object.hasOwn(model!.apps, manual)
            "
            class="line accent"
            @click="openApp(manual)"
          >
            添加 {{ manual }}
          </button>
          <button
            v-for="pkg in filtered"
            :key="pkg"
            class="line"
            @click="openApp(pkg)"
          >
            <AppIcon :id="pkg" /><span class="grow"
              >{{ label(pkg)
              }}<small v-if="label(pkg) !== pkg">{{ pkg }}</small></span
            ><Plus />
          </button>
        </section>
      </template>
      <template v-if="page === 'app' || page === 'global'">
        <p v-if="page === 'global'">
          全局配置在开机时应用，保存后需重启手机。错误配置可能导致系统无法正常启动。
        </p>
        <section>
          <button
            class="line"
            role="switch"
            :aria-checked="enabled"
            @click="enabled = !enabled"
          >
            <span class="grow">{{
              page === "global" ? "启用全局覆盖" : "启用 Hook"
            }}</span><span class="switch" />
          </button>
          <label v-if="page === 'app'" class="line"
            >用途<input
              class="grow"
              v-model="desc"
              placeholder="选填，例如中国节假日"
          /></label>
        </section>
        <template v-if="page === 'app'">
          <p v-if="id === 'android'">
            仅作用于
            system_server，修改后需重启手机。错误配置可能导致系统无法正常启动。
          </p>
          <h2>进程范围</h2>
          <section>
            <label
              v-for="(text, key) in {
                all: '所有进程',
                main: '仅主进程',
                custom: '自定义进程',
              }"
              :key="key"
              class="line"
              ><input type="radio" v-model="mode" :value="key" />{{
                text
              }}</label
            >
            <div class="line" v-if="mode === 'custom'">
              <textarea
                v-model="processes"
                rows="3"
                placeholder="每行一个完整进程名，留空将跳过所有进程"
              />
            </div>
          </section>
        </template>
        <template
          v-for="(title, key) in page === 'global' ? globalFields : fields"
          :key="key"
        >
          <h2>
            {{ title }} <small>{{ key }}</small>
          </h2>
          <section>
            <label class="line" v-if="model!.shared.length"
              >公共引用<select class="grow" v-model="sections[key].ref">
                <option value="">不引用</option>
                <option
                  v-for="s in model!.shared"
                  :key="s.name"
                  :value="s.name"
                >
                  {{ s.name }}
                </option>
              </select></label
            >
            <div
              v-for="(v, k) in inherited(sections[key].ref)"
              :key="k"
              class="line"
            >
              <span class="grow"
                ><small>{{ k }}</small
                >{{ v }}</span
              >
              <button
                class="accent"
                :disabled="sections[key].rows.some((r) => r[0] === k)"
                @click="sections[key].rows.push([k, v])"
              >
                覆盖
              </button>
            </div>
            <Rows :rows="sections[key].rows" />
          </section>
        </template>
        <section
          class="actions"
          v-if="page === 'app' && Object.hasOwn(model!.apps, id)"
        >
          <button v-if="id !== 'android'" class="line" @click="stop([id])">
            <OctagonPause />强制停止应用
          </button>
          <button class="line danger" @click="remove">
            <Trash2 />删除配置
          </button>
        </section>
      </template>
      <template v-if="page === 'shared'">
        <p>
          编辑公共键值表会影响引用它的所有应用。整套应用模板和嵌套合并可在 YAML
          中编辑。
        </p>
        <section>
          <button
            class="line"
            v-for="s in model!.shared"
            :key="s.name"
            @click="openGroup(s)"
          >
            <span class="grow"
              >{{ s.name
              }}<small
                >{{ s.key }} · {{ Object.keys(s.values).length }} 项</small
              ></span
            ><ChevronRight />
          </button>
          <button class="line accent" @click="openGroup()">
            <Plus />新建公共配置
          </button>
        </section>
      </template>
      <template v-if="page === 'group'">
        <section>
          <label class="line"
            >引用名称<input
              class="grow"
              v-model="groupName"
              :readonly="!!group"
              placeholder="例如 chc" /></label
          ><Rows :rows="rows" />
        </section>
        <p>保存后将更新所有引用该配置的应用。</p>
      </template>
      <template v-if="page === 'yaml' || page === 'backup'">
        <p>
          {{
            page === "backup"
              ? "请核对上次备份，确认恢复后将替换当前配置。"
              : "手动编辑 config.yml，保存前会校验配置。"
          }}
          上限 128 KiB。
        </p>
        <textarea
          class="code"
          v-model="raw"
          :readonly="page === 'backup'"
          autocapitalize="off"
          spellcheck="false"
          aria-label="YAML 配置"
        />
      </template>
      <footer
        v-if="['yaml', 'backup', 'app', 'group', 'global'].includes(page)"
      >
        <button @click="back">取消</button>
        <button
          class="primary"
          @click="page === 'yaml' || page === 'backup' ? commit() : submit()"
        >
          {{ page === "backup" ? "确认恢复" : "保存" }}
        </button>
      </footer>
    </fieldset>
    <div class="busy" v-if="busy">处理中…</div>
    <div v-if="dialog" class="shade" @click.self="back()">
      <section role="dialog">
        <p>{{ dialog.message }}</p>
        <div class="buttons">
          <button :disabled="moving" @click="back">取消</button
          ><button class="danger" :disabled="moving" @click="accept">
            {{ dialog.ok }}
          </button>
        </div>
      </section>
    </div>
  </main>
</template>
