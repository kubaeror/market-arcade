/** Fallback display naming for APIs that return SKU/base ids without names. */

const PREFIXES = ['skin-', 'sticker-', 'crate-', 'key-', 'collectible-', 'agent-', 'patch-']
const WEAR_TOKENS = new Set(['fn', 'mw', 'ft', 'ww', 'bs'])
const EDITION_TOKENS = new Set(['normal', 'stattrak', 'souvenir'])

/**
 * Turns a catalog SKU like `skin-ak47-redline_ft_normal` or a base id like
 * `crate-4669` into a readable fallback label. Used only where an endpoint
 * (container odds/results) does not include the catalog display name.
 */
export function prettySkuName(sku: string): string {
  let value = sku
  for (const prefix of PREFIXES) {
    if (value.startsWith(prefix)) {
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
  const words = parts
    .join(' ')
    .replace(/[-]+/g, ' ')
    .split(/\s+/)
    .filter(Boolean)
  if (words.length === 0) {
    return sku
  }
  return words
    .map((word) => {
      if (/^ak\d*$/i.test(word)) {
        return word.toUpperCase()
      }
      if (/^\d+$/.test(word)) {
        return word
      }
      return word.charAt(0).toUpperCase() + word.slice(1)
    })
    .join(' ')
}

export function prettyVariantSuffix(sku: string): string {
  const parts = sku.split('_')
  if (parts.length >= 3) {
    const edition = parts[parts.length - 1]
    const wear = parts[parts.length - 2]
    if (WEAR_TOKENS.has(wear) && EDITION_TOKENS.has(edition)) {
      const wearLabel = wear.toUpperCase()
      const editionLabel = edition === 'stattrak' ? 'StatTrak' : edition === 'souvenir' ? 'Souvenir' : ''
      return [wearLabel, editionLabel].filter(Boolean).join(' · ')
    }
  }
  return ''
}
