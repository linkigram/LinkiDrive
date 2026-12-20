import { it, expect, vi, afterEach } from "vitest";
import { render, cleanup, fireEvent } from "@testing-library/svelte";
import Login from "./Login.svelte";
afterEach(cleanup);
const login = (stage: string) => {
  const update = vi.fn();
  return {
    update,
    view: render(Login, {
      auth: { stage },
      busy: false,
      lang: "ru",
      t: (r: string) => r,
      update,
    }),
  };
};
it("accepts a user phone without any developer credentials", async () => {
  const { update, view } = login("phone");
  const input = view.container.querySelector("input")!;
  expect(input.type).toBe("tel");
  await fireEvent.input(input, { target: { value: "+10000000000" } });
  await fireEvent.submit(input.form!);
  expect(update).toHaveBeenCalledWith("login", {
    mode: "phone",
    value: "+10000000000",
  });
});
it("keeps secrets masked during two-step verification and recovery", () => {
  for (const stage of ["password", "restore"]) {
    const { view } = login(stage);
    expect(view.container.querySelector("input")?.type).toBe("password");
    view.unmount();
  }
});
it("never asks the end user for API credentials", () => {
  const { view } = login("unconfigured");
  expect(view.container.querySelectorAll("input")).toHaveLength(0);
  expect(view.container.textContent).not.toContain("API Hash");
});
