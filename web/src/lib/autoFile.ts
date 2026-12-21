/** Auto-file rule form conversions and human-readable condition summaries. */

import type { AutoFileConditions, AutoFileRuleInput } from '../api/types'
import { humanizeIdentifier } from './inventory'

export const AUTO_FILE_SOURCES = [
  'vault',
  'market',
  'container',
  'trade_up',
  'stickercraft',
  'sticker_craft',
  'armory',
  'exchange',
  'quest_reward',
  'reward',
  'wanted',
  'quiet',
  'lot_house',
  'liquidation',
]

export const AUTO_FILE_CONTAINER_TYPES = [
  { value: 'case', label: 'Weapon Case' },
  { value: 'sticker_capsule', label: 'Sticker Capsule' },
  { value: 'souvenir_package', label: 'Souvenir Package' },
  { value: 'pins_capsule', label: 'Pins Capsule' },
]

export interface AutoFileFormState {
  name: string
  lockerId: string
  category: string
  containerType: string
  rarity: string
  collection: string
  minValueDollars: string
  tag: string
  source: string
  armory: '' | 'true' | 'false'
}

export const EMPTY_AUTO_FILE_FORM: AutoFileFormState = {
  name: '',
  lockerId: '',
  category: '',
  containerType: '',
  rarity: '',
  collection: '',
  minValueDollars: '',
  tag: '',
  source: '',
  armory: '',
}

/** Parses a non-negative USD string to integer cents; returns null if blank/invalid. */
export function parseMinValueCents(input: string): number | null | 'invalid' {
  const cleaned = input.trim().replace(/[$,\s]/g, '')
  if (cleaned === '') {
    return null
  }
  if (!/^\d+(\.\d{0,2})?$/.test(cleaned)) {
    return 'invalid'
  }
  const [whole, fraction = ''] = cleaned.split('.')
  const cents = Number(whole) * 100 + Number((fraction + '00').slice(0, 2))
  return Number.isSafeInteger(cents) && cents >= 0 ? cents : 'invalid'
}

export function buildConditionsFromForm(
  form: AutoFileFormState,
): { conditions: AutoFileConditions; error: string | null } {
  const conditions: AutoFileConditions = {}
  if (form.category) conditions.category = form.category
  if (form.containerType) conditions.container_type = form.containerType
  if (form.rarity) conditions.rarity = form.rarity
  if (form.collection) conditions.collection = form.collection
  if (form.tag.trim()) conditions.tag = form.tag.trim()
  if (form.source) conditions.source = form.source
  if (form.armory) conditions.armory = form.armory === 'true'
  const min = parseMinValueCents(form.minValueDollars)
  if (min === 'invalid') {
    return { conditions, error: 'Minimum value must be a non-negative USD amount.' }
  }
  if (min != null) {
    conditions.min_value_cents = min
  }
  if (!hasAnyCondition(conditions)) {
    return { conditions, error: 'Choose at least one condition (category, rarity, value, tag, source, container type or Armory).' }
  }
  return { conditions, error: null }
}

export function buildRuleInputFromForm(
  form: AutoFileFormState,
): { input: AutoFileRuleInput | null; error: string | null } {
  if (!form.lockerId) {
    return { input: null, error: 'Pick a target locker.' }
  }
  const { conditions, error } = buildConditionsFromForm(form)
  if (error) {
    return { input: null, error }
  }
  const trimmedName = form.name.trim()
  return {
    input: {
      name: trimmedName ? trimmedName : null,
      enabled: true,
      locker_id: form.lockerId,
      conditions,
    },
    error: null,
  }
}

export function hasAnyCondition(conditions: AutoFileConditions): boolean {
  return Boolean(
    conditions.category ||
      conditions.container_type ||
      conditions.rarity ||
      conditions.collection ||
      conditions.min_value_cents != null ||
      conditions.tag ||
      conditions.source ||
      conditions.armory != null,
  )
}

export function formFromRule(rule: {
  name?: string | null
  locker_id: string
  conditions: AutoFileConditions
}): AutoFileFormState {
  const c = rule.conditions
  return {
    name: rule.name ?? '',
    lockerId: rule.locker_id,
    category: c.category ?? '',
    containerType: c.container_type ?? '',
    rarity: c.rarity ?? '',
    collection: c.collection ?? '',
    minValueDollars:
      c.min_value_cents != null ? (c.min_value_cents / 100).toFixed(2) : '',
    tag: c.tag ?? '',
    source: c.source ?? '',
    armory: c.armory === true ? 'true' : c.armory === false ? 'false' : '',
  }
}

export function conditionSummary(conditions: AutoFileConditions): string {
  const parts: string[] = []
  if (conditions.category) parts.push(`Category ${humanizeIdentifier(conditions.category)}`)
  if (conditions.container_type) parts.push(`Container ${humanizeIdentifier(conditions.container_type)}`)
  if (conditions.rarity) parts.push(`Rarity ${humanizeIdentifier(conditions.rarity)}`)
  if (conditions.collection) parts.push(`Collection ${humanizeIdentifier(conditions.collection)}`)
  if (conditions.min_value_cents != null) {
    parts.push(`Unit FVM ≥ $${(conditions.min_value_cents / 100).toFixed(2)}`)
  }
  if (conditions.tag) parts.push(`Tag ${conditions.tag}`)
  if (conditions.source) parts.push(`Source ${conditions.source}`)
  if (conditions.armory === true) parts.push('Armory acquisitions')
  if (conditions.armory === false) parts.push('Non-Armory acquisitions')
  return parts.length > 0 ? parts.join(' · ') : 'No conditions'
}
