import { expect, type Page } from "@playwright/test";

export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** A measured element: its selector, and the box it actually occupies. */
export interface Measured {
  selector: string;
  index: number;
  box: Box;
}

/**
 * Wait until the page has settled without assuming how long that takes: fonts
 * loaded, and no finite animation or transition still running. Ambient
 * animations that loop forever are presentation and never "finish", so they
 * are excluded; layout must not depend on them.
 */
export async function settle(page: Page): Promise<void> {
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  await expect
    .poll(
      () =>
        page.evaluate(async () => {
          // Two frames, so animations started by the last DOM change exist.
          for (let frame = 0; frame < 2; frame++)
            await new Promise((resolve) => requestAnimationFrame(resolve));
          return document.getAnimations().filter((animation) => {
            const timing = animation.effect?.getComputedTiming();
            // A just-mounted animation is pending before it runs; both count.
            return (
              (animation.playState === "running" || animation.pending) &&
              timing !== undefined &&
              timing.iterations !== Infinity
            );
          }).length;
        }),
      { message: "finite animations and transitions to finish" },
    )
    .toBe(0);
}

/**
 * Measure every element matching `selector` that is rendered. For text-bearing
 * HTML the box is the union of the glyph line boxes, not the element's padded
 * box, so an overlap means ink actually collides. For SVG text and shapes it is
 * the rendered bounding box.
 */
export async function measure(
  page: Page,
  selector: string,
  inkOnly = false,
): Promise<Measured[]> {
  return page.evaluate(
    ({ selector, inkOnly }) => {
      const results: { selector: string; index: number; box: Box }[] = [];
      document.querySelectorAll(selector).forEach((element, index) => {
        const style = getComputedStyle(element);
        if (style.display === "none" || style.visibility === "hidden") return;
        let rects: DOMRect[] = [];
        if (inkOnly && !(element instanceof SVGElement)) {
          const range = document.createRange();
          range.selectNodeContents(element);
          rects = [...range.getClientRects()].filter(
            (r) => r.width > 0 && r.height > 0,
          );
        }
        if (rects.length === 0) {
          const r = element.getBoundingClientRect();
          if (r.width === 0 || r.height === 0) return;
          rects = [r];
        }
        results.push({
          selector,
          index,
          box: {
            left: Math.min(...rects.map((r) => r.left)),
            top: Math.min(...rects.map((r) => r.top)),
            right: Math.max(...rects.map((r) => r.right)),
            bottom: Math.max(...rects.map((r) => r.bottom)),
          },
        });
      });
      return results;
    },
    { selector, inkOnly },
  );
}

/** Overlap area in px², allowing a sub-pixel tolerance on each edge. */
export function overlap(a: Box, b: Box, tolerance = 0.5): number {
  const width =
    Math.min(a.right, b.right) - Math.max(a.left, b.left) - tolerance;
  const height =
    Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) - tolerance;
  return width > 0 && height > 0 ? width * height : 0;
}

const describe = (m: Measured) =>
  `${m.selector}[${m.index}] (${Math.round(m.box.left)},${Math.round(m.box.top)})-(${Math.round(m.box.right)},${Math.round(m.box.bottom)})`;

/** Assert that nothing matching `a` overlaps anything matching `b`. Both must be present. */
export async function expectDisjoint(
  page: Page,
  a: string,
  b: string,
  options: { inkA?: boolean; inkB?: boolean; optionalA?: boolean } = {},
): Promise<void> {
  const left = await measure(page, a, options.inkA);
  const right = await measure(page, b, options.inkB);
  if (!options.optionalA)
    expect.soft(left, `${a} is rendered`).not.toHaveLength(0);
  expect.soft(right, `${b} is rendered`).not.toHaveLength(0);
  const collisions = left.flatMap((x) =>
    right
      .filter((y) => overlap(x.box, y.box) > 0)
      .map((y) => `${describe(x)} overlaps ${describe(y)}`),
  );
  expect.soft(collisions, `${a} must not overlap ${b}`).toEqual([]);
}

/** Assert that SVG paths matching `paths` never pass through the ink of `text`. */
export async function expectPathsClearOf(
  page: Page,
  paths: string,
  text: string,
  inkText = true,
): Promise<void> {
  const targets = await measure(page, text, inkText);
  expect.soft(targets, `${text} is rendered`).not.toHaveLength(0);
  const hits = await page.evaluate(
    ({ paths, boxes }) => {
      const found: string[] = [];
      document
        .querySelectorAll<SVGGeometryElement>(paths)
        .forEach((path, index) => {
          const ctm = path.getScreenCTM();
          if (!ctm || typeof path.getTotalLength !== "function") return;
          // Skip paths that are not rendered (a hidden variant, display:none).
          const box = path.getBoundingClientRect();
          const style = getComputedStyle(path);
          if (
            (box.width === 0 && box.height === 0) ||
            style.visibility === "hidden" ||
            style.display === "none" ||
            style.stroke === "none"
          )
            return;
          const length = path.getTotalLength();
          for (let at = 0; at <= length; at += 2) {
            const p = path.getPointAtLength(at).matrixTransform(ctm);
            const box = boxes.find(
              (b) =>
                p.x > b.left && p.x < b.right && p.y > b.top && p.y < b.bottom,
            );
            if (box) {
              found.push(
                `${paths}[${index}] crosses text at (${Math.round(p.x)},${Math.round(p.y)})`,
              );
              return;
            }
          }
        });
      return found;
    },
    { paths, boxes: targets.map((t) => t.box) },
  );
  expect.soft(hits, `${paths} must stay clear of ${text}`).toEqual([]);
}

/** Assert every element matching `selector` lies wholly inside `container` and is not clipped by its own box. */
export async function expectUnclipped(
  page: Page,
  selector: string,
  container: string,
): Promise<void> {
  const problems = await page.evaluate(
    ({ selector, container }) => {
      const out: string[] = [];
      const holder = document.querySelector(container);
      if (!holder) return [`${container} is not rendered`];
      const outer = holder.getBoundingClientRect();
      const items = [...holder.querySelectorAll<HTMLElement>(selector)];
      if (items.length === 0)
        return [`${selector} is not rendered inside ${container}`];
      items.forEach((element, index) => {
        const r = element.getBoundingClientRect();
        if (r.width === 0) return;
        if (
          r.left < outer.left - 0.5 ||
          r.right > outer.right + 0.5 ||
          r.top < outer.top - 0.5 ||
          r.bottom > outer.bottom + 0.5
        )
          out.push(`${selector}[${index}] extends outside ${container}`);
        if (element.scrollWidth > element.clientWidth + 1)
          out.push(
            `${selector}[${index}] text is clipped (${element.scrollWidth} > ${element.clientWidth})`,
          );
      });
      return out;
    },
    { selector, container },
  );
  expect
    .soft(problems, `${selector} must be fully visible in ${container}`)
    .toEqual([]);
}

/**
 * Assert the rendered font size of every element matching `selector` is at
 * least `minimum` px, including the scale an SVG viewBox applies.
 */
export async function expectReadable(
  page: Page,
  selector: string,
  minimum: number,
): Promise<void> {
  const sizes = await page.evaluate((selector) => {
    return [...document.querySelectorAll(selector)]
      .filter((element) => getComputedStyle(element).display !== "none")
      .map((element, index) => {
        let size = parseFloat(getComputedStyle(element).fontSize);
        if (element instanceof SVGGraphicsElement) {
          const ctm = element.getScreenCTM();
          if (ctm) size *= Math.hypot(ctm.a, ctm.b);
        }
        return { index, size };
      });
  }, selector);
  expect.soft(sizes, `${selector} is rendered`).not.toHaveLength(0);
  const small = sizes
    .filter((s) => s.size < minimum)
    .map((s) => `${selector}[${s.index}] renders at ${s.size.toFixed(1)}px`);
  expect
    .soft(small, `${selector} must render at ${minimum}px or larger`)
    .toEqual([]);
}

/**
 * Assert WCAG contrast of an element's text against the page background,
 * accounting for colour alpha and ancestor opacity.
 */
export async function expectContrast(
  page: Page,
  selector: string,
  minimum: number,
): Promise<void> {
  const ratios = await page.evaluate((selector) => {
    const parse = (value: string) => {
      const n = value.match(/[\d.]+/g)?.map(Number) ?? [0, 0, 0, 1];
      return { r: n[0] ?? 0, g: n[1] ?? 0, b: n[2] ?? 0, a: n[3] ?? 1 };
    };
    const luminance = (c: { r: number; g: number; b: number }) => {
      const channel = (v: number) => {
        const s = v / 255;
        return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
      };
      return (
        0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
      );
    };
    const background = parse(getComputedStyle(document.body).backgroundColor);
    return [...document.querySelectorAll<HTMLElement>(selector)].map(
      (element, index) => {
        const color = parse(getComputedStyle(element).color);
        let alpha = color.a;
        for (
          let node: Element | null = element;
          node;
          node = node.parentElement
        )
          alpha *= parseFloat(getComputedStyle(node).opacity);
        const blended = {
          r: color.r * alpha + background.r * (1 - alpha),
          g: color.g * alpha + background.g * (1 - alpha),
          b: color.b * alpha + background.b * (1 - alpha),
        };
        const [hi, lo] = [luminance(blended), luminance(background)].sort(
          (x, y) => y - x,
        ) as [number, number];
        return { index, ratio: (hi + 0.05) / (lo + 0.05) };
      },
    );
  }, selector);
  expect.soft(ratios, `${selector} is rendered`).not.toHaveLength(0);
  const faint = ratios
    .filter((r) => r.ratio < minimum)
    .map((r) => `${selector}[${r.index}] contrast ${r.ratio.toFixed(2)}:1`);
  expect
    .soft(faint, `${selector} must reach ${minimum}:1 contrast`)
    .toEqual([]);
}

/**
 * Assert that elements matching `selector` draw nothing through a CSS
 * pseudo-element that this witness would need to measure. With `textOnly`,
 * only pseudo-elements that render glyphs (watermarks, suffixes) are refused;
 * otherwise every ornament must be a real element, because a ::before/::after
 * cannot be hit-tested or measured.
 */
export async function expectNoPseudoOrnament(
  page: Page,
  selector: string,
  options: { textOnly?: boolean } = {},
): Promise<void> {
  const found = await page.evaluate(
    ({ selector, textOnly }) => {
      const out: string[] = [];
      document.querySelectorAll(selector).forEach((element, index) => {
        for (const pseudo of ["::before", "::after"]) {
          const content = getComputedStyle(element, pseudo).content;
          if (content === "none" || content === "normal") continue;
          if (textOnly && /^["']\s*["']$/.test(content)) continue;
          out.push(`${selector}[${index}]${pseudo} content ${content}`);
        }
      });
      return out;
    },
    { selector, textOnly: options.textOnly ?? false },
  );
  expect
    .soft(
      found,
      `${selector} must carry ${options.textOnly ? "text" : "ornaments"} as elements, not pseudo-elements`,
    )
    .toEqual([]);
}

const BUNDLED_FACES = [
  "IBM Plex Sans Condensed",
  "IBM Plex Mono",
  "IBM Plex Serif",
];

/**
 * Assert every element that renders its own text resolves to a bundled face
 * first, so layout never depends on the fonts a host happens to have.
 */
export async function expectBundledFonts(page: Page): Promise<void> {
  const strays = await page.evaluate((faces) => {
    const out = new Set<string>();
    document.querySelectorAll("body *").forEach((element) => {
      const ownText = [...element.childNodes].some(
        (n) => n.nodeType === Node.TEXT_NODE && n.textContent?.trim(),
      );
      if (!ownText) return;
      const style = getComputedStyle(element);
      if (style.display === "none" || style.visibility === "hidden") return;
      const first =
        style.fontFamily
          .split(",")[0]
          ?.trim()
          .replace(/^["']|["']$/g, "") ?? "";
      const name = `${element.tagName.toLowerCase()}.${[...element.classList].join(".")}`;
      if (!faces.includes(first)) out.add(`${name} uses ${first}`);
      // Faces load lazily, so check the exact face this element renders with.
      else if (!document.fonts.check(`${style.fontWeight} 12px "${first}"`))
        out.add(
          `${name} renders ${first} ${style.fontWeight} before it loaded`,
        );
    });
    return [...out];
  }, BUNDLED_FACES);
  expect
    .soft(strays, "all rendered text uses a loaded bundled face")
    .toEqual([]);
  // An invalid token (for example a self-reference) silently resets every
  // font shorthand that uses it to inherited text, so check the tokens too.
  const tokens = await page.evaluate(() => {
    const root = getComputedStyle(document.documentElement);
    return ["--font-display", "--font-mono", "--font-serif"].map(
      (name) => `${name}: ${root.getPropertyValue(name).trim()}`,
    );
  });
  expect
    .soft(tokens, "font tokens resolve to the bundled faces")
    .toEqual([
      '--font-display: "IBM Plex Sans Condensed", "Arial Narrow", sans-serif',
      '--font-mono: "IBM Plex Mono", ui-monospace, monospace',
      '--font-serif: "IBM Plex Serif", Georgia, serif',
    ]);
}

/**
 * Assert every element matching `selector` receives pointer input at its
 * centre: nothing else is stacked over it.
 */
export async function expectHittable(
  page: Page,
  selector: string,
): Promise<void> {
  const blocked = await page.evaluate((selector) => {
    const out: string[] = [];
    document
      .querySelectorAll<HTMLElement>(selector)
      .forEach((element, index) => {
        const r = element.getBoundingClientRect();
        if (r.width === 0) return;
        const hit = document.elementFromPoint(
          r.left + r.width / 2,
          r.top + r.height / 2,
        );
        if (!hit || !(hit === element || element.contains(hit)))
          out.push(
            `${selector}[${index}] is covered by ${hit ? `${hit.tagName.toLowerCase()}.${[...hit.classList].join(".")}` : "nothing"}`,
          );
      });
    return out;
  }, selector);
  expect.soft(blocked, `${selector} must receive pointer input`).toEqual([]);
}
