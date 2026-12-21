/**
 * Static display facets mirrored from the committed launch catalog (v1.0.0).
 * The Market API accepts filter ids (`rarity`, `collection`, `wear`,
 * `edition`) but does not expose a facets endpoint yet; keeping the label maps
 * here lets the deep filter panel offer real options without shipping the
 * 1.2 MB catalog file in the browser bundle. Unknown ids returned by future
 * catalogs still render via humanized fallback labels.
 */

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
  { value: 'rarity_rare_weapon', label: 'Mil-Spec Grade', color: '#4b69ff' },
  { value: 'rarity_mythical', label: 'Remarkable', color: '#8847ff' },
  { value: 'rarity_mythical_weapon', label: 'Restricted', color: '#8847ff' },
  { value: 'rarity_legendary', label: 'Exotic', color: '#d32ce6' },
  { value: 'rarity_legendary_weapon', label: 'Classified', color: '#d32ce6' },
  { value: 'rarity_ancient', label: 'Extraordinary', color: '#eb4b4b' },
  { value: 'rarity_ancient_weapon', label: 'Covert', color: '#eb4b4b' },
  { value: 'rarity_contraband', label: 'Contraband', color: '#e4ae39' },
  { value: 'rarity_contraband_weapon', label: 'Contraband', color: '#e4ae39' },
]

export const COLLECTION_OPTIONS: FacetOption[] = [
  { value: 'collection-set-assault', label: 'The Assault Collection' },
  { value: 'collection-set-cobblestone', label: 'The Cobblestone Collection' },
  { value: 'collection-set-community-19', label: 'The Clutch Collection' },
  { value: 'collection-set-community-2', label: 'The Phoenix Collection' },
  { value: 'collection-set-community-24', label: 'The CS20 Collection' },
  { value: 'collection-set-community-26', label: 'The Fracture Collection' },
  {
    value: 'collection-set-community-27',
    label: 'The Operation Broken Fang Collection',
  },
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
  { value: 'collection-set-community-9', label: 'The Shadow Collection' },
  { value: 'collection-set-dust', label: 'The Dust Collection' },
  { value: 'collection-set-inferno', label: 'The Inferno Collection' },
  { value: 'collection-set-vertigo', label: 'The Vertigo Collection' },
  { value: 'collection-set-weapons-i', label: 'The Arms Deal Collection' },
]

export function rarityLabel(id: string, fallback?: string | null): string {
  return RARITY_OPTIONS.find((item) => item.value === id)?.label ?? fallback ?? id
}

export function rarityColor(id: string, fallback?: string | null): string {
  return RARITY_OPTIONS.find((item) => item.value === id)?.color ?? fallback ?? '#8b8b8b'
}

export function wearLabel(id: string | null | undefined): string | null {
  if (!id) {
    return null
  }
  return WEAR_OPTIONS.find((item) => item.value === id)?.label ?? id
}

export function editionLabel(id: string | null | undefined): string | null {
  if (!id) {
    return null
  }
  if (id === 'stattrak') {
    return 'StatTrak™'
  }
  return EDITION_OPTIONS.find((item) => item.value === id)?.label ?? id
}
