import { describe, it, expect, vi } from "vitest";
import { render, fireEvent } from "@testing-library/svelte";
import { filtered, pathTo, size } from "./model";
import Login from "./Login.svelte";
const folder = {
  name: "Photos",
  folder: true,
  id: "1",
  size: 0,
  date: 30,
  parent: "",
  parts: 0,
  favorite: false,
};
const file = {
  ...folder,
  folder: false,
  id: "2",
  parent: "1",
  name: "Апрель.jpg",
  size: 1024,
  favorite: true,
};
describe("Explorer", () => {
  it("searches globally and keeps folder boundaries", () => {
    expect(filtered([folder, file], 1, "", "", "name", false)).toEqual([
      folder,
    ]);
    expect(filtered([folder, file], 1, "", "АПР", "name", false)).toEqual([
      file,
    ]);
    expect(pathTo([folder, file], "2")).toEqual([folder, file]);
    expect(size(1024)).toBe("1 KiB");
  });
  it("shows only starred items", () =>
    expect(filtered([folder, file], 3, "", "", "date", true)).toEqual([file]));
});
it("offers QR login without transmitting a phone number", async () => {
  const update = vi.fn();
  const view = render(Login, {
    auth: { stage: "phone" },
    busy: false,
    lang: "en",
    t: (_r: string, e: string) => e,
    update,
  });
  await fireEvent.click(view.getByText("Use QR code"));
  expect(update).toHaveBeenCalledWith("login", { mode: "qr" });
});
