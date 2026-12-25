/**
 * Fallback display facets mirrored from the committed expanded catalog
 * (16 categories, 17 rarities, 42 collections). The Market and VAULT730 filter
 * panels prefer `GET /api/market/facets` (see `facetVocabularyFromApi` below);
 * these label maps are kept only as an error/empty fallback so filters still
 * work offline or during rollout.
 */

import { humanizeKey } from './format'

export interface FacetOption {
  value: string
  label: string
  color?: string
}

export const WEAR_OPTIONS: FacetOption[] = [
  { value: 'fn', label: 'Factory New' },
  { value: 'mw', label: 'Minimal Wear' },
  { value: 'ft', label: 'Field-Tested' },
  { value: 'ww', label: 'Well-Worn' },
  { value: 'bs', label: 'Battle-Scarred' },
]

export const EDITION_OPTIONS: FacetOption[] = [
  { value: 'normal', label: 'Normal' },
  { value: 'stattrak', label: 'StatTrak™' },
  { value: 'souvenir', label: 'Souvenir' },
]

export const RARITY_OPTIONS: FacetOption[] = [
  { value: 'rarity_common', label: 'Base Grade', color: '#b0c3d9' },
  { value: 'rarity_common_weapon', label: 'Consumer Grade', color: '#b0c3d9' },
  { value: 'rarity_uncommon_weapon', label: 'Industrial Grade', color: '#5e98d9' },
  { value: 'rarity_rare', label: 'High Grade', color: '#4b69ff' },
  { value: 'rarity_rare_character', label: 'Distinguished', color: '#4b69ff' },
  { value: 'rarity_rare_weapon', label: 'Mil-Spec Grade', color: '#4b69ff' },
  { value: 'rarity_mythical', label: 'Remarkable', color: '#8847ff' },
  { value: 'rarity_mythical_character', label: 'Exceptional', color: '#8847ff' },
  { value: 'rarity_mythical_weapon', label: 'Restricted', color: '#8847ff' },
  { value: 'rarity_legendary', label: 'Exotic', color: '#d32ce6' },
  { value: 'rarity_legendary_character', label: 'Superior', color: '#d32ce6' },
  { value: 'rarity_legendary_weapon', label: 'Classified', color: '#d32ce6' },
  { value: 'rarity_ancient', label: 'Extraordinary', color: '#eb4b4b' },
  { value: 'rarity_ancient_character', label: 'Master', color: '#eb4b4b' },
  { value: 'rarity_ancient_weapon', label: 'Covert', color: '#eb4b4b' },
  { value: 'rarity_contraband', label: 'Contraband', color: '#e4ae39' },
  { value: 'rarity_contraband_weapon', label: 'Contraband', color: '#e4ae39' },
]

export const COLLECTION_OPTIONS: FacetOption[] = [
  { value: 'collection-set-assault', label: 'The Assault Collection' },
  { value: 'collection-set-cobblestone', label: 'The Cobblestone Collection' },
  { value: 'collection-set-community-11', label: 'The Wildfire Collection' },
  { value: 'collection-set-community-13', label: 'The Gamma Collection' },
  { value: 'collection-set-community-15', label: 'The Glove Collection' },
  { value: 'collection-set-community-16', label: 'The Spectrum Collection' },
  { value: 'collection-set-community-19', label: 'The Clutch Collection' },
  { value: 'collection-set-community-2', label: 'The Phoenix Collection' },
  { value: 'collection-set-community-20', label: 'The Horizon Collection' },
  { value: 'collection-set-community-21', label: 'The Danger Zone Collection' },
  { value: 'collection-set-community-22', label: 'The Prisma Collection' },
  { value: 'collection-set-community-23', label: 'The Shattered Web Collection' },
  { value: 'collection-set-community-24', label: 'The CS20 Collection' },
  { value: 'collection-set-community-26', label: 'The Fracture Collection' },
  {
    value: 'collection-set-community-27',
    label: 'The Operation Broken Fang Collection',
  },
  { value: 'collection-set-community-28', label: 'The Snakebite Collection' },
  { value: 'collection-set-community-3', label: 'The Huntsman Collection' },
  {
    value: 'collection-set-community-30',
    label: 'The Dreams & Nightmares Collection',
  },
  { value: 'collection-set-community-31', label: 'The Recoil Collection' },
  { value: 'collection-set-community-32', label: 'The Revolution Collection' },
  { value: 'collection-set-community-33', label: 'The Kilowatt Collection' },
  { value: 'collection-set-community-34', label: 'The Gallery Collection' },
  { value: 'collection-set-community-35', label: 'The Fever Collection' },
  { value: 'collection-set-community-4', label: 'The Breakout Collection' },
  { value: 'collection-set-community-5', label: 'The Vanguard Collection' },
  { value: 'collection-set-community-6', label: 'The Chroma Collection' },
  { value: 'collection-set-community-7', label: 'The Chroma 2 Collection' },
  { value: 'collection-set-community-8', label: 'The Falchion Collection' },
  { value: 'collection-set-community-9', label: 'The Shadow Collection' },
  { value: 'collection-set-dust', label: 'The Dust Collection' },
  { value: 'collection-set-esports-iii', label: 'The eSports 2014 Summer Collection' },
  { value: 'collection-set-inferno', label: 'The Inferno Collection' },
  { value: 'collection-set-kc-drboom', label: 'Dr Boom Charm Collection' },
  { value: 'collection-set-kc-missinglink', label: 'Missing Link Charm Collection' },
  {
    value: 'collection-set-kc-ml-community-01',
    label: 'Missing Link Community Charm Collection',
  },
  { value: 'collection-set-kc-weapon-01', label: 'Small Arms Charm Collection' },
  { value: 'collection-set-op10-characters', label: 'Broken Fang Agents' },
  { value: 'collection-set-op11-characters', label: 'Operation Riptide Agents' },
  { value: 'collection-set-op9-characters', label: 'Shattered Web Agents' },
  { value: 'collection-set-vertigo', label: 'The Vertigo Collection' },
  { value: 'collection-set-weapons-i', label: 'The Arms Deal Collection' },
  { value: 'collection-set-weapons-ii', label: 'The Arms Deal 2 Collection' },
]

export function rarityLabel(id: string, fallback?: string | null): string {
  const known = RARITY_OPTIONS.find((item) => item.value === id)?.label
  if (known) {
    return known
  }
  if (fallback) {
    return fallback
  }
  const cleaned = id.replace(/^rarity_/, '').replace(/[_-]+/g, ' ').trim()
  return cleaned ? humanizeKey(cleaned) : 'Unknown rarity'
}

export function rarityColor(id: string, fallback?: string | null): string {
  return RARITY_OPTIONS.find((item) => item.value === id)?.color ?? fallback ?? '#8b8b8b'
}

export function wearLabel(id: string | null | undefined): string | null {
  if (!id) {
    return null
  }
  return WEAR_OPTIONS.find((item) => item.value === id)?.label ?? humanizeKey(id)
}

export function editionLabel(id: string | null | undefined): string | null {
  if (!id) {
    return null
  }
  if (id === 'stattrak') {
    return 'StatTrak™'
  }
  return EDITION_OPTIONS.find((item) => item.value === id)?.label ?? humanizeKey(id)
}

export interface FacetVocabulary {
  wears: FacetOption[]
  editions: FacetOption[]
  rarities: FacetOption[]
  collections: FacetOption[]
  stickerTypes: FacetOption[]
  stickerEffects: FacetOption[]
  tournaments: FacetOption[]
  teams: FacetOption[]
}

/**
 * Builds filter-panel vocabulary from `GET /api/market/facets`, with the
 * static launch-catalog lists above kept only as an error/empty fallback.
 */
export function facetVocabularyFromApi(
  data:
    | {
        wears?: Array<{ id: string; name: string; count: number }>
        editions?: Array<{ id: string; name: string; count: number }>
        rarities?: Array<{ id: string; name: string; color: string; count: number }>
        collections?: Array<{ id: string; name: string; count: number }>
        sticker_types?: Array<{ id: string; name: string; count: number }>
        sticker_effects?: Array<{ id: string; name: string; count: number }>
        tournaments?: Array<{ id: string; name: string; count: number }>
        teams?: Array<{ id: string; name: string; count: number }>
      }
    | undefined,
): FacetVocabulary {
  const wears = (data?.wears ?? []).map((item) => ({ value: item.id, label: item.name }))
  const editions = (data?.editions ?? []).map((item) => ({ value: item.id, label: item.name }))
  const rarities = (data?.rarities ?? []).map((item) => ({
    value: item.id,
    label: item.name,
    color: item.color,
  }))
  const collections = (data?.collections ?? []).map((item) => ({
    value: item.id,
    label: item.name,
  }))
  const toOptions = (
    rows: Array<{ id: string; name: string; count?: number }> | undefined,
  ): FacetOption[] =>
    (rows ?? []).map((item) => ({
      value: item.id,
      label: item.name,
    }))
  return {
    wears: wears.length > 0 ? wears : WEAR_OPTIONS,
    editions: editions.length > 0 ? editions : EDITION_OPTIONS,
    rarities: rarities.length > 0 ? rarities : RARITY_OPTIONS,
    collections: collections.length > 0 ? collections : COLLECTION_OPTIONS,
    stickerTypes: toOptions(data?.sticker_types),
    stickerEffects: toOptions(data?.sticker_effects),
    tournaments: toOptions(data?.tournaments),
    teams: toOptions(data?.teams),
  }
}

export function collectionLabel(collection: string | null): string {
  if (!collection) {
    return 'Shared knife / glove pool'
  }
  return (
    COLLECTION_OPTIONS.find((option) => option.value === collection)?.label ??
    humanizeKey(collection.replace(/^collection-set-/, '').replace(/-/g, ' '))
  )
}
