/** CS.MONEY-style purple campaign hero base used on every storefront slide. */
export const PURPLE_HERO_GRADIENT =
  'linear-gradient(115deg, #4b2ed8 0%, #6450e6 38%, #806cf5 68%, #b7a7ff 100%)'

/** Campaign accent is allowed only in badges, chips, glows or subtle overlays. */
export function heroAccentOverlay(accent: string | undefined): string {
  return `radial-gradient(circle at 78% 28%, ${accent || '#ccd2ff'}33, transparent 46%)`
}
