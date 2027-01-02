// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import StartupSection from "./Startup";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const dict: Record<string, string> = {
  startup_title: "Startup",
  startup_description: "Auto start",
  startup_loading: "Loading",
  startup_managed: "Managed",
  startup_enabled: "Start at sign-in",
  admin_enabled: "Run as administrator",
  admin_hint: "Admin hint",
  admin_needs_startup: "Needs startup",
  admin_restart: "Restarting",
  admin_not_elevated: "Currently not running as administrator",
  admin_restart_now: "Restart as administrator",
};
vi.mock("../i18n", () => ({ useT: () => ({ t: (k: string) => dict[k] ?? k }) }));

beforeEach(() => invoke.mockReset());
afterEach(cleanup);

describe("StartupSection admin elevation status", () => {
  it("warns and offers one-click restart when admin mode is enabled but current process is not elevated", async () => {
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "get_startup_status") return { enabled: true, managed: false };
      if (cmd === "get_admin_mode") return { supported: true, available: true, enabled: true, elevated: false };
      if (cmd === "set_admin_mode") return { supported: true, available: true, enabled: true, elevated: true };
      return null;
    });
    render(<StartupSection />);
    await screen.findByText("Currently not running as administrator");
    const btn = screen.getByRole("button", { name: "Restart as administrator" });
    fireEvent.click(btn);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("set_admin_mode", { enabled: true }));
    await waitFor(() => expect(screen.queryByText("Currently not running as administrator")).toBeNull());
  });

  it("hides the warning when already running elevated", async () => {
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "get_startup_status") return { enabled: true, managed: false };
      if (cmd === "get_admin_mode") return { supported: true, available: true, enabled: true, elevated: true };
      return null;
    });
    render(<StartupSection />);
    await screen.findByText("Run as administrator");
    expect(screen.queryByText("Currently not running as administrator")).toBeNull();
  });
});
