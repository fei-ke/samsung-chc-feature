import { onUnmounted, ref, shallowRef, type Ref } from "vue";

type Dialog = {
  message: string;
  ok: string;
  run: () => void;
  discard?: boolean;
};

// Only store depth in WebView history. Drafts and callbacks stay in memory.
export function useNavigation<Page extends string>(
  home: Page,
  busy: Ref<boolean>,
  snapshot: (page: Page) => string,
  clearMessages: () => void,
) {
  const page = shallowRef<Page>(home);
  const dialog = shallowRef<Dialog>();
  const moving = ref(false);
  const pages = [home];
  let original = "";
  let afterPop: (() => void) | undefined;
  const depth = () => pages.length - 1 + Number(!!dialog.value);
  const push = (level: number) => history.pushState({ chcDepth: level }, "");

  function show(to: Page) {
    page.value = to;
    original = snapshot(to);
    clearMessages();
    window.scrollTo(0, 0);
  }

  function go(to: Page) {
    pages.push(to);
    push(depth());
    show(to);
  }

  function ask(message: string, ok: string, run: () => void, discard = false) {
    dialog.value = { message, ok, run, discard };
    push(depth());
  }

  function rewind(count: number, done: () => void) {
    if (moving.value) return;
    moving.value = true;
    afterPop = done;
    history.go(-count);
  }

  function leave() {
    dialog.value = undefined;
    pages.pop();
    show(pages[pages.length - 1]);
  }

  function accept() {
    const current = dialog.value;
    if (!current) return;
    if (current.discard) return rewind(2, leave);
    rewind(1, () => {
      dialog.value = undefined;
      current.run();
    });
  }

  function back() {
    if (!moving.value && !busy.value && depth()) history.back();
  }

  function reset() {
    if (!depth()) return;
    return new Promise<void>((resolve) => {
      rewind(depth(), () => {
        pages.length = 1;
        dialog.value = undefined;
        show(home);
        resolve();
      });
    });
  }

  function onPop(event: PopStateEvent) {
    const target = event.state?.chcDepth;
    if (!Number.isInteger(target)) return;
    if (afterPop) {
      const done = afterPop;
      afterPop = undefined;
      moving.value = false;
      done();
      return;
    }
    const level = depth();
    // Ignore forward entries left over from a previous edit.
    if (target > level) {
      rewind(target - level, () => {});
      return;
    }
    if (target === level) return;
    // Keep the current editor mounted while saving or asking about its draft.
    const dirty = !dialog.value && snapshot(page.value) !== original;
    const keep = busy.value || dirty ? level : level - 1;
    for (let i = target + 1; i <= keep; i++) push(i);
    if (busy.value) return;
    if (dialog.value) dialog.value = undefined;
    else if (dirty)
      ask("当前修改尚未保存，确定放弃修改？", "放弃修改", leave, true);
    else leave();
  }

  window.addEventListener("popstate", onPop);
  onUnmounted(() => window.removeEventListener("popstate", onPop));
  // A reload loses in-memory form state. Return to the original module entry.
  const previous = history.state?.chcDepth;
  if (previous > 0) rewind(previous, () => {});
  else history.replaceState({ chcDepth: 0 }, "");

  return { page, dialog, moving, go, ask, accept, back, reset };
}
