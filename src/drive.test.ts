import { it, expect, vi } from "vitest";
import { fireEvent, render, waitFor } from "@testing-library/svelte";
import Drive from "./Drive.svelte";
const request = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: request }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
it("opens folders, selects a file, triggers a star operation and navigates to transfers", async () => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
  const items = [
    {
      id: "p",
      name: "Projects",
      size: 0,
      folder: true,
      date: 2,
      parent: "",
      favorite: false,
      parts: 0,
    },
    {
      id: "f",
      name: "Report.docx",
      size: 5,
      folder: false,
      date: 4,
      parent: "p",
      favorite: false,
      parts: 1,
    },
  ];
  request.mockImplementation(async (_cmd, { op }) =>
    op === "list" ? items : op === "queue" ? [] : null,
  );
  const fail = vi.fn();
  const view = render(Drive, {
    t: (_ru: string, en: string) => en,
    fail,
    update: vi.fn(),
    theme: "light",
    accent: "#5867aa",
    lang: "en",
    profile: { name: "Test", premium: false },
  });
  await waitFor(() => expect(view.getByText("Report.docx")).toBeTruthy());
  await fireEvent.click(
    view.container.querySelector("nav button:nth-child(2)")!,
  );
  await fireEvent.dblClick(view.getByText("Projects"));
  await fireEvent.click(view.getByText("Report.docx"));
  await fireEvent.click(view.getByTitle("Star"));
  expect(request).toHaveBeenCalledWith("request", {
    op: "star",
    args: { ids: ["f"], on: true },
  });
  await fireEvent.click(
    view.container.querySelector("nav button:nth-child(5)")!,
  );
  expect(view.getByText("No active transfers")).toBeTruthy();
  expect(fail).not.toHaveBeenCalled();
  view.unmount();
});
