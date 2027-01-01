<script lang="ts">
  import Icon from "./Icon.svelte";
  import { api } from "./lib/api";
  import { t } from "./lib/i18n.svelte";
  import { contrast, DEFAULTS, isColor, LIMITS, ROLES, theme, THEMES, type Role } from "./lib/theme.svelte";

  let { onerror }: { onerror: (e: unknown) => void } = $props();

  let fonts = $state.raw<{ name: string; mono: boolean }[]>([]);
  api.fonts().then((f) => (fonts = f), (e) => onerror(e));

  const own = $derived(theme.value.colors?.[theme.base] ?? {});
  const paper = $derived(theme.value.wallpaper);
  const hard = $derived([theme.colors.main, theme.colors.side, theme.colors.rail].some((c) => contrast(theme.colors.text, c) < 4.5));
  const percent = (v: number) => `${Math.round(v * 100)} %`;
  const pixels = (v: number) => `${v} px`;
  const sliders = [
    ["zoom", "themeZoom", 0.05, percent],
    ["spacing", "themeSpacing", 0.1, percent],
    ["rounding", "themeRounding", 0.1, percent],
    ["code_size", "themeCodeSize", 1, pixels],
  ] as const;
  // The size of the page would change under the pointer: only once released.
  const moment = (key: string) => (key === "zoom" ? "onchange" : "oninput");

  async function pick() {
    try {
      const source = await api.pickImage();
      if (!source) return;
      const file = await api.addWallpaper(source);
      theme.set({ wallpaper: { opacity: 0.25, blur: 0, ...paper, file } });
    } catch (e) {
      onerror(e);
    }
  }
  function typed(role: Role, input: HTMLInputElement) {
    const color = input.value.trim().replace(/^#?/, "#").toLowerCase();
    if (isColor(color)) theme.setColor(role, color);
    else input.value = theme.colors[role];
  }
</script>

{#snippet slider(label: string, value: number, [min, max]: readonly [number, number], step: number, show: (v: number) => string, set: (v: number) => void, when = "oninput")}
  <label class="line">
    {label}
    <span class="slide">
      <input type="range" {min} {max} {step} {value} style:--part={`${((value - min) / (max - min)) * 100}%`} aria-valuetext={show(value)} {...{ [when]: (e: Event) => set(Number((e.currentTarget as HTMLInputElement).value)) }} />
      <output>{show(value)}</output>
    </span>
  </label>
{/snippet}

<section>
  <h2>{t("appearance")}</h2>
  <p class="muted">{t("appearanceHelp")}</p>
  <div class="themes" role="group" aria-label={t("appearance")}>
    {#each THEMES as p (p.id)}
      {const c = $derived({ ...p.colors, ...theme.value.colors?.[p.id] })}
      <button aria-pressed={theme.base === p.id} onclick={() => theme.set({ base: p.id })}>
        <span class="sample" style:background={c.main} aria-hidden="true">
          <i style:background={c.rail}></i>
          <i style:background={c.side}></i>
          <b style:background={c.text}></b>
          <b style:background={c.muted}></b>
          <b style:background={c.accent}></b>
        </span>
        {t(`theme-${p.id}`)}
      </button>
    {/each}
  </div>

  <h3>{t("themeColors")}</h3>
  <div class="colors">
    {#each ROLES as role (role)}
      <div>
        <input type="color" aria-label={t(`color-${role}`)} value={theme.colors[role]} oninput={(e) => theme.setColor(role, e.currentTarget.value)} />
        <span>{t(`color-${role}`)}</span>
        <input class="code" aria-label={`${t(`color-${role}`)} (#)`} value={theme.colors[role]} spellcheck="false" maxlength="7" onchange={(e) => typed(role, e.currentTarget)} />
        <button class="icon" style:visibility={own[role] ? "visible" : "hidden"} title={t("backToDefault")} aria-label={`${t("backToDefault")} (${t(`color-${role}`)})`} onclick={() => theme.setColor(role)}><Icon name="close" size={14} /></button>
      </div>
    {/each}
  </div>
  {#if hard}<p class="warn" role="status">{t("themeHard")}</p>{/if}
  {#if Object.keys(own).length}<button class="quiet" onclick={() => theme.setColors({})}>{t("themeColorsReset")}</button>{/if}

  <h3>{t("themeFonts")}</h3>
  {#each [["font", "themeFont"], ["code_font", "themeCodeFont"]] as const as [key, label]}
    {const list = $derived(fonts.filter((f) => key === "font" || f.mono))}
    {const chosen = $derived(theme.value[key] ?? "")}
    <label class="line">
      {t(label)}
      <select value={chosen} onchange={(e) => theme.set({ [key]: e.currentTarget.value || undefined })}>
        <option value="">{t("themeFontDefault")}</option>
        {#if chosen && !list.some((f) => f.name === chosen)}<option value={chosen}>{t("themeFontAbsent", { name: chosen })}</option>{/if}
        {#each list as f (f.name)}<option value={f.name}>{f.name}</option>{/each}
      </select>
    </label>
  {/each}

  <h3>{t("themeLayout")}</h3>
  {#each sliders as [key, label, step, show]}
    {@render slider(t(label), theme.value[key] ?? DEFAULTS[key], LIMITS[key], step, show, (v) => theme.set({ [key]: v === DEFAULTS[key] ? undefined : v }), moment(key))}
  {/each}

  <h3>{t("wallpaper")}</h3>
  <div class="choices">
    <button class="quiet" onclick={pick}>{t(paper ? "wallpaperChange" : "wallpaperPick")}</button>
    {#if paper}<button class="quiet" onclick={() => theme.set({ wallpaper: undefined })}>{t("wallpaperRemove")}</button>{/if}
  </div>
  {#if paper}
    {@render slider(t("wallpaperOpacity"), paper.opacity, LIMITS.opacity, 0.05, percent, (opacity) => theme.set({ wallpaper: { ...paper, opacity } }))}
    {@render slider(t("wallpaperBlur"), paper.blur, LIMITS.blur, 1, pixels, (blur) => theme.set({ wallpaper: { ...paper, blur } }))}
  {/if}
</section>

<style>
  .themes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(130px, 1fr));
    gap: 10px;
  }
  .themes button {
    padding: 6px;
    border-radius: 12px;
    font-weight: 500;
  }
  .themes button:hover {
    background: var(--hover);
  }
  .themes button[aria-pressed="true"] {
    background: var(--accent);
    color: var(--on-accent);
  }
  .sample {
    position: relative;
    display: grid;
    align-content: center;
    gap: 6px;
    height: 64px;
    margin-bottom: 6px;
    padding: 12px 10px 0 42%;
    border-radius: 8px;
    overflow: hidden;
  }
  .sample i {
    position: absolute;
    inset: 0 0 auto;
    height: 12px;
  }
  .sample i + i {
    inset: 12px auto 0 0;
    width: 32%;
    height: auto;
  }
  .sample b {
    height: 5px;
    border-radius: 3px;
  }
  .sample b + b {
    width: 70%;
  }
  .sample b + b + b {
    width: 45%;
    height: 9px;
  }
  h3 {
    margin: 22px 0 8px;
    font-size: 14px;
    font-weight: 600;
  }
  .colors {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(340px, 1fr));
    gap: 6px 24px;
    margin-bottom: 12px;
  }
  .colors div {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .colors span {
    flex: 1;
  }
  .colors .code {
    width: 92px;
    font-family: var(--mono);
    font-size: 12px;
  }
  input[type="color"] {
    flex: none;
    width: 34px;
    min-height: 0;
    height: 34px;
    padding: 0;
    border: 2px solid var(--line);
    overflow: hidden;
    cursor: pointer;
  }
  input[type="color"]::-webkit-color-swatch-wrapper {
    padding: 0;
  }
  input[type="color"]::-webkit-color-swatch {
    border: 0;
    border-radius: 0;
  }
  .warn {
    color: var(--sun);
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 8px;
  }
  .line select,
  .slide {
    width: 280px;
  }
  .slide {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .slide input {
    flex: 1;
    min-width: 0;
    min-height: 0;
    padding: 0;
    height: 20px;
    background: none;
    box-shadow: none;
    appearance: none;
    cursor: pointer;
  }
  .slide input::-webkit-slider-runnable-track {
    height: 6px;
    border-radius: 3px;
    background: linear-gradient(90deg, var(--accent) var(--part), var(--line) var(--part));
  }
  .slide input::-webkit-slider-thumb {
    appearance: none;
    width: 16px;
    height: 16px;
    translate: 0 -5px;
    border-radius: 50%;
    background: var(--strong);
  }
  output {
    width: 48px;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-bottom: 12px;
  }
  p {
    margin: 0 0 12px;
  }
  h2 {
    margin: 0 0 4px;
    font-size: 17px;
    color: var(--strong);
  }
  section {
    margin-bottom: 14px;
    padding: 20px;
    border-radius: 16px;
    background: var(--side-bg);
  }
</style>
