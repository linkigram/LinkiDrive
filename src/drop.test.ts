import { afterEach, expect, it, vi } from "vitest";
import { render, fireEvent, cleanup, waitFor } from "@testing-library/svelte";
import Drive from "./Drive.svelte";
const { invoke, listeners } = vi.hoisted(() => ({
  invoke: vi.fn(),
  listeners: new Map<string, (event: { payload: number[] }) => void>(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, fn: (event: { payload: number[] }) => void) => {
    listeners.set(name, fn);
    return () => listeners.delete(name);
  },
}));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  vi.unstubAllGlobals();
});
it("moves onto a folder, imports an OS drop there and exports outside the window", async () => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
  const base = { date: 1, parent: "", favorite: false, size: 1, parts: 1 };
  const items = [
    { ...base, id: "a", name: "file.txt", folder: false },
    { ...base, id: "b", name: "Folder", folder: true },
  ];
  invoke.mockImplementation(async (_cmd, { op }) =>
    op === "list" ? items : [],
  );
  const view = render(Drive, {
    lang: "ru",
    theme: "light",
    accent: "#465ade",
    t: (s: string) => s,
    fail: vi.fn(),
    update: vi.fn(),
    profile: { name: "Test", premium: false },
  });
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("request", { op: "queue", args: {} }),
  );
  await fireEvent.click(view.container.querySelectorAll("nav button")[1]);
  const source = view.getByTitle("file.txt");
  const folder = view.getByTitle("Folder");
  Object.defineProperty(source, "setPointerCapture", { value: vi.fn() });
  Object.defineProperty(document, "elementFromPoint", {
    configurable: true,
    value: (x: number) => (x < 0 ? null : folder),
  });
  const pointer = async (type: string, x: number) => {
    const event = new MouseEvent(type, {
      bubbles: true,
      clientX: x,
      clientY: 20,
      buttons: type === "pointerup" ? 0 : 1,
    });
    Object.defineProperties(event, {
      pointerId: { value: 5 },
      isPrimary: { value: true },
    });
    await fireEvent(source, event);
  };
  await pointer("pointerdown", 12);
  await pointer("pointermove", 120);
  await pointer("pointerup", 120);
  expect(invoke).toHaveBeenCalledWith("request", {
    op: "move",
    args: { ids: ["a"], parent: "b" },
  });
  listeners.get("dropped")!({ payload: [120, 20] });
  expect(invoke).toHaveBeenCalledWith("request", {
    op: "upload",
    args: { drop: true, parent: "b" },
  });
  await pointer("pointerdown", 12);
  await pointer("pointermove", 120);
  await pointer("pointerup", -10);
  expect(invoke).toHaveBeenCalledWith("request", {
    op: "export_drop",
    args: { ids: ["a"] },
  });
  Reflect.deleteProperty(document, "elementFromPoint");
});
