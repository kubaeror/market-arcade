/** Fallback display naming for APIs that return SKU/base ids without names. */

const PREFIXES = [
  ['skin-', 'Skin'],
  ['sticker-', 'Sticker'],
  ['crate-', 'Container'],
  ['key-', 'Key'],
  ['collectible-', 'Collectible'],
  ['agent-', 'Agent'],
  ['patch-', 'Patch'],
  ['music_kit-', 'Music Kit'],
  ['music-kit-', 'Music Kit'],
  ['keychain-', 'Charm'],
  ['graffiti-', 'Graffiti'],
] as const

const WEAR_TOKENS = new Set(['fn', 'mw', 'ft', 'ww', 'bs'])
const EDITION_TOKENS = new Set(['normal', 'stattrak', 'souvenir'])

const ACRONYMS = new Set([
  'ak',
  'awp',
  'm4a1',
  'm4a4',
  'usp',
  'ssg',
  'mp5',
  'mp7',
  'mp9',
  'p90',
  'p250',
  'mac',
  'galil',
  'famas',
  'tec',
  'cz75',
  'mag',
  'sg',
  'xm1014',
  'm249',
  'negev',
  'nova',
  'scar',
  'g3sg1',
  'bizon',
  'r8',
  'hkp2000',
  'dual',
])

/**
 * Turns a catalog SKU like `skin-ak47-redline_ft_normal` or a base id like
 * `crate-4669` into a readable fallback label. Used only where an endpoint or
 * lookup does not provide the catalog display name; raw ids are never shown as
 * the primary label.
 */
export function prettySkuName(sku: string): string {
  if (!sku.trim()) {
    return 'Unknown item'
  }
  let value = sku.trim()
  let category = 'Item'
  for (const [prefix, label] of PREFIXES) {
    if (value.startsWith(prefix)) {
      category = label
      value = value.slice(prefix.length)
      break
    }
  }
  if (value.endsWith('_stack')) {
    value = value.slice(0, -'_stack'.length)
  }
  const parts = value.split('_')
  if (parts.length >= 3) {
    const maybeEdition = parts[parts.length - 1]
    const maybeWear = parts[parts.length - 2]
    if (EDITION_TOKENS.has(maybeEdition) && WEAR_TOKENS.has(maybeWear)) {
      parts.splice(parts.length - 2, 2)
    }
  } else if (parts.length === 2) {
    const last = parts[parts.length - 1]
    if (WEAR_TOKENS.has(last) || EDITION_TOKENS.has(last)) {
      parts.pop()
    }
  }
  const joined = parts.join(' ').replace(/-+/g, ' ').trim()
  if (!joined || /^[0-9a-f]+$/i.test(joined)) {
    return `${category} #${value.replace(/^[-_]+/, '') || sku}`
  }
  const words = joined.split(/\s+/).filter(Boolean)
  return words
    .map((word) => {
      const lower = word.toLowerCase()
      if (ACRONYMS.has(lower) || /^[a-z]+\d+[a-z0-9-]*$/i.test(word)) {
        return word.toUpperCase()
      }
      if (/^\d+$/.test(word)) {
        return word
      }
      return word.charAt(0).toUpperCase() + word.slice(1)
    })
    .join(' ')
}
