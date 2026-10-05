import { expect, test, type Page } from "@playwright/test";
import { installFixtureHost } from "./host-fixture";
import {
  expectContrast,
  expectBundledFonts,
  expectDisjoint,
  expectHittable,
  expectNoPseudoOrnament,
  expectPathsClearOf,
  expectReadable,
  expectUnclipped,
  settle,
} from "./geometry";

// Base component layout witness (agent-plans/2026-10-04-desktop-base-component-repair.md).
// Every step waits on observable state (ARIA state, visibility, finished
// animations); no assertion depends on how long the app takes to get there.

const profiles = ["subdued", "ritual", "deranged"] as const;
type Profile = (typeof profiles)[number];

/** Smallest rendered label size the workstation may use for readable text. */
const MIN_LABEL_PX = 9;

async function firstRun(page: Page, profile: Profile): Promise<void> {
  await installFixtureHost(page);
  await page.goto("/");
  const detent = page.getByRole("radio", { name: new RegExp(profile, "i") });
  await detent.click();
  await expect(detent).toHaveAttribute("aria-checked", "true");
  await expect(page.locator(".intensity-shell")).toHaveAttribute(
    "data-intensity",
    profile,
  );
  await settle(page);
  await expectBundledFonts(page);
}

async function selection(page: Page, profile: Profile): Promise<void> {
  await firstRun(page, profile);
  await page.getByRole("button", { name: /continue/i }).click();
  await expect(
    page.locator(".ritual-catalog .motif-rule-host").first(),
  ).toBeVisible();
  await settle(page);
  await expectBundledFonts(page);
}

async function viewer(page: Page, profile: Profile): Promise<void> {
  await selection(page, profile);
  await page.locator(".ritual-catalog .motif-rule-host").first().click();
  const enter = page.locator(".enter-workstation");
  await expect(enter).toBeEnabled();
  await enter.click();
  await expect(page.getByRole("button", { name: /^Inspect / })).toHaveCount(4);
  await settle(page);
  await expectBundledFonts(page);
}

for (const profile of profiles) {
  test.describe(`${profile} profile`, () => {
    test("first-run calibration instruments do not collide", async ({
      page,
    }) => {
      await firstRun(page, profile);
      await expectDisjoint(page, ".calibration-specimen", ".profile-detents");
      await expectDisjoint(page, ".specimen-index", ".profile-detents", {
        inkA: true,
      });
      await expectDisjoint(page, ".specimen-copy", ".advisory");
      await expectDisjoint(page, ".calibration-frame", ".advisory");
      await expectDisjoint(page, ".surface-watermark", ".brand", {
        optionalA: true,
      });
      await expectUnclipped(page, ".rule *", ".advisory");
      await expectDisjoint(page, ".surface-watermark", "#intensity-title", {
        inkB: true,
        optionalA: true,
      });
      await expectNoPseudoOrnament(
        page,
        ".selector, .selector *, .brand, .brand *",
        { textOnly: true },
      );
      if (profile === "deranged") {
        await expectDisjoint(
          page,
          ".capability-instrument",
          ".calibration-frame",
        );
        await expectDisjoint(
          page,
          ".capability-instrument",
          ".profile-detents",
        );
      }
    });

    test("selection surface keeps its copy, choices and entry legible", async ({
      page,
    }) => {
      await selection(page, profile);
      await expectDisjoint(page, ".selection-field .lede", ".choice-row", {
        inkA: true,
      });
      await expectDisjoint(page, ".fixture-disclaimer", ".choice-row", {
        inkA: true,
      });
      await expectDisjoint(page, ".surface-watermark", ".brand-anchor", {
        optionalA: true,
      });
      await expectDisjoint(page, ".surface-watermark", "#selection-title", {
        inkB: true,
      });
      await expectContrast(page, ".enter-workstation span", 3);
      // Host linkage lives under the catalog and never reaches entry, even open.
      await expectDisjoint(page, ".host-link", ".enter-workstation");
      await page.locator(".host-link summary").click();
      await expect(page.locator(".host-link")).toHaveAttribute("open", "");
      await settle(page);
      await expectDisjoint(page, ".host-link", ".enter-workstation");
      await expectNoPseudoOrnament(
        page,
        ".selection-field, .selection-field *, .brand-anchor, .brand-anchor *",
        { textOnly: true },
      );
    });

    test("viewer identity, projection and camera stay separate", async ({
      page,
    }) => {
      await viewer(page, profile);
      // Motif paths are sampled along their length: a terminal path draws
      // separate marks, so its bounding box says nothing about where ink is.
      await expectPathsClearOf(
        page,
        ".identity-anchor .frame-motif path",
        ".identity-copy strong",
      );
      await expectDisjoint(
        page,
        ".identity-anchor .back-seal",
        ".identity-copy strong",
        { inkB: true },
      );
      // The plate's contents carry no pseudo ornaments; the plate itself may
      // wear its frame family's edge caps, but no pseudo-element text.
      await expectNoPseudoOrnament(page, ".identity-anchor *");
      await expectNoPseudoOrnament(page, ".identity-anchor", {
        textOnly: true,
      });
      await expectDisjoint(
        page,
        ".surface-watermark",
        ".identity-copy strong",
        { inkB: true, optionalA: true },
      );
      await expectUnclipped(page, ".mode-switch button", ".mode-anchor");
      await expectDisjoint(page, ".camera-instrument", ".mode-anchor");
      await expectDisjoint(
        page,
        ".camera-instrument",
        ".rank-inscription, .technical-rank text",
        { inkB: true },
      );
      await expectReadable(
        page,
        ".rank-inscription, .technical-rank text",
        MIN_LABEL_PX,
      );
      await expectReadable(page, ".node-ports, .node-role", MIN_LABEL_PX);
      // Larger labels must still fit their plates and the space above them.
      await expectPathsClearOf(
        page,
        ".node-engraving",
        ".node-label, .node-role, .node-ports",
        false,
      );
      if (profile !== "subdued")
        await expectDisjoint(page, ".rank-inscription", ".node-chassis");
      if (profile !== "subdued") {
        await expectPathsClearOf(
          page,
          ".machine-spine, .chassis-rail, .chassis-outline",
          ".ritual-machine-title, .ritual-machine-subtitle",
          false,
        );
        await expectDisjoint(
          page,
          ".surface-watermark",
          ".ritual-machine-kicker, .ritual-machine-title, .ritual-machine-subtitle",
        );
      }
    });

    test("inspector header and dismiss are whole and clear of the node", async ({
      page,
    }) => {
      await viewer(page, profile);
      await page.getByRole("button", { name: /^Inspect vigil-report/ }).click();
      const inspector = page.locator(".local-inspector");
      await expect(inspector).toBeVisible();
      await settle(page);
      await expectUnclipped(
        page,
        ".inspector-dismiss, .inspector-actions button",
        ".local-inspector",
      );
      const lines = await page
        .locator(".local-inspector .instrument-heading .eyebrow")
        .evaluate((el) => {
          // Count rendered line boxes: distinct tops of the text's rects.
          const range = document.createRange();
          range.selectNodeContents(el);
          return new Set(
            [...range.getClientRects()].map((r) => Math.round(r.top)),
          ).size;
        });
      expect
        .soft(lines, "inspector heading wraps to at most two lines")
        .toBeLessThanOrEqual(2);
      await expectDisjoint(
        page,
        ".local-inspector",
        ".node:has(.outer-contour)",
      );
    });

    test("the instrument rail holds one lens at a time without overlap", async ({
      page,
    }) => {
      const rail =
        ".mode-anchor, .camera-instrument, .hypillary-seal, .schema-lens-seal, .legend-seal, .attention-rail";
      await viewer(page, profile);
      await page.locator(".schema-lens-seal").click();
      await expect(page.locator(".schema-lens")).toBeVisible();
      await settle(page);
      await expectDisjoint(page, ".schema-lens", rail);
      await page.locator(".legend-seal").click();
      await expect(page.locator(".legend")).toBeVisible();
      // One lens slot: summoning the Key replaces the Static Plan lens.
      await expect(page.locator(".schema-lens")).toHaveCount(0);
      await settle(page);
      await expectDisjoint(page, ".legend", rail);
      await page.locator(".hypillary-seal").click();
      await expect(page.locator(".legend")).toHaveCount(0);
      await expectDisjoint(
        page,
        ".schema-lens-seal strong",
        ".schema-lens-seal small",
        {
          inkA: true,
          inkB: true,
        },
      );
      await expectHittable(
        page,
        ".hypillary-seal, .schema-lens-seal, .legend-seal",
      );
    });

    test("keyboard focus follows inspection into the rail", async ({
      page,
    }) => {
      await viewer(page, profile);
      await page.getByRole("button", { name: /^Inspect vigil-report/ }).click();
      await expect(page.locator(".local-inspector")).toBeVisible();
      // Deepening compact inspection moves it into the rail as a Ward.
      await page.getByRole("button", { name: "DEEPEN" }).focus();
      await page.keyboard.press("Enter");
      await expect(page.locator(".local-inspector")).toHaveAttribute(
        "data-expanded",
        "true",
      );
      await expect(
        page.getByRole("button", { name: "CONDENSE" }),
      ).toBeFocused();
      // Condensing moves it back beside its node; pinning moves it again.
      await page.keyboard.press("Enter");
      await expect(page.getByRole("button", { name: "DEEPEN" })).toBeFocused();
      await page.getByRole("button", { name: /Pin inspector/ }).focus();
      await page.keyboard.press("Enter");
      await expect(page.locator(".local-inspector")).toHaveAttribute(
        "data-pinned",
        "true",
      );
      await expect(
        page.getByRole("button", { name: /Return inspector/ }),
      ).toBeFocused();
    });

    test("a lens summoned from the keyboard takes focus", async ({ page }) => {
      await viewer(page, profile);
      for (const [seal, lens] of [
        [".schema-lens-seal", ".schema-lens"],
        [".legend-seal", ".legend"],
      ] as const) {
        await page.locator(seal).focus();
        await page.keyboard.press("Enter");
        await expect(page.locator(lens)).toBeVisible();
        // The lens sits above its seal and earlier in tab order; focus moves
        // to its first control rather than leaving the reader behind it.
        await expect(page.locator(`${lens} button`).first()).toBeFocused();
        // The slot scrolls vertically only: no sideways scrolling or scrollbar.
        const overflowX = await page
          .locator(lens)
          .evaluate((el) => getComputedStyle(el).overflowX);
        expect
          .soft(overflowX, `${lens} never scrolls sideways`)
          .toMatch(/^(hidden|clip)$/);
      }
    });

    test("pinned and expanded inspection join the rail without collisions", async ({
      page,
    }) => {
      const rail =
        ".mode-anchor, .camera-instrument, .hypillary-seal, .schema-lens-seal, .legend-seal, .attention-rail";
      await viewer(page, profile);
      await page.getByRole("button", { name: /^Inspect vigil-report/ }).click();
      await expect(page.locator(".local-inspector")).toBeVisible();
      await page.getByRole("button", { name: /Pin inspector/ }).click();
      await expect(page.locator(".local-inspector")).toHaveAttribute(
        "data-pinned",
        "true",
      );
      await settle(page);
      await expectDisjoint(page, ".local-inspector", rail);
      await expectHittable(page, ".inspector-actions button");
      await page.locator(".inspector-actions button").nth(1).click();
      await expect(page.locator(".local-inspector")).toHaveAttribute(
        "data-expanded",
        "true",
      );
      await settle(page);
      await expectDisjoint(page, ".local-inspector", rail);
      await expectHittable(
        page,
        ".inspector-actions button, .inspector-tabs button",
      );
      await page.locator(".schema-lens-seal").click();
      await expect(page.locator(".schema-lens")).toBeVisible();
      await settle(page);
      await expectDisjoint(page, ".local-inspector", ".schema-lens");
      await expectDisjoint(page, ".schema-lens", rail);
    });
  });
}
