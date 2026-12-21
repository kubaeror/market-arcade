/** Contact/network presentation helpers: trust levels, service links, paths. */

import type { Contact, PathView } from '../api/types'
import { humanizeKey } from './format'

export const MAX_TRUST_LEVEL = 5

export function trustPips(level: number): Array<'filled' | 'empty'> {
  const clamped = Math.max(0, Math.min(MAX_TRUST_LEVEL, Math.round(level)))
  return Array.from({ length: MAX_TRUST_LEVEL }, (_, index) => (index < clamped ? 'filled' : 'empty'))
}

export function clampTrustLevel(level: number): number {
  if (!Number.isFinite(level)) {
    return 0
  }
  return Math.max(0, Math.min(MAX_TRUST_LEVEL, Math.floor(level)))
}

export function trustProgress(contact: Pick<Contact, 'level' | 'xp' | 'next_level_xp'>): {
  percent: number
  label: string
} {
  const level = clampTrustLevel(contact.level)
  if (level >= MAX_TRUST_LEVEL) {
    return { percent: 100, label: 'Max trust' }
  }
  if (!contact.next_level_xp || contact.next_level_xp <= 0) {
    return { percent: 0, label: `${contact.xp} trust XP` }
  }
  return {
    percent: Math.min(100, Math.round((contact.xp / contact.next_level_xp) * 100)),
    label: `${contact.xp} / ${contact.next_level_xp} trust XP`,
  }
}

export function nextPerkFor(contact: Pick<Contact, 'perks' | 'level' | 'unlocked'>): {
  label: string
  locked: boolean
} {
  if (!contact.unlocked) {
    const first = [...contact.perks].sort((a, b) => a.level - b.level)[0]
    return {
      label: first ? `L1 perk: ${first.name}` : 'Trust perks revealed on unlock',
      locked: true,
    }
  }
  const next = contact.perks
    .filter((perk) => perk.level > contact.level)
    .sort((a, b) => a.level - b.level)[0]
  if (!next) {
    return { label: 'All trust perks unlocked', locked: false }
  }
  return { label: `Next L${next.level}: ${next.name}`, locked: true }
}

export interface ServiceAction {
  label: string
  to: string
  description: string
}

const SERVICE_ACTIONS: Record<string, ServiceAction> = {
  exchange_partner: {
    label: 'Open Exchange',
    to: '/exchange?tab=trade',
    description: 'Trade with this contact in the Exchange trade builder.',
  },
  liquidity_desk: {
    label: 'Liquidity Desk',
    to: '/exchange?tab=trade',
    description: 'Negotiate a block trade in the Exchange trade builder.',
  },
  whale_desk: {
    label: 'Whale Desk',
    to: '/exchange?tab=trade',
    description: 'Build a large block trade through the Exchange.',
  },
  wanted_board: {
    label: 'Wanted ads',
    to: '/exchange?tab=wanted',
    description: 'Browse and post escrowed buy orders on the Wanted Board.',
  },
  quiet_desk: {
    label: 'Open Quiet desk',
    to: '/exchange?tab=quiet',
    description: 'Private indications, negotiated deals, Exposure and leak risk.',
  },
  liquidation_desk: {
    label: 'Liquidation lots',
    to: '/exchange?tab=lots&lot=liquidation',
    description: 'Inspect and bid on failed-firm liquidation lots.',
  },
  liquidation_lots: {
    label: 'Liquidation lots',
    to: '/exchange?tab=lots&lot=liquidation',
    description: 'Inspect and bid on failed-firm liquidation lots.',
  },
  collector_circle: {
    label: 'Collector Auctions',
    to: '/exchange?tab=lots&lot=auctions',
    description: 'Consign rare pieces once Iris reaches Trust L3.',
  },
  certification: {
    label: 'Curator Certification',
    to: '/inventory',
    description: 'Open Inventory to certify eligible rare instances at Iris’s desk.',
  },
  vault_store: {
    label: 'Open VAULT730',
    to: '/vault',
    description: 'Browse the VAULT730 storefront, promotions and stock.',
  },
  intake_desk: {
    label: 'Open VAULT730',
    to: '/vault',
    description: 'Sell to VAULT730 and watch intake states and quotas.',
  },
  trend_contracts: {
    label: 'Predictions',
    to: '/predictions',
    description: 'View prediction markets on world events and trends.',
  },
  info_network: {
    label: 'Newsroom',
    to: '/news',
    description: 'Read the newsroom, wires and Gazette.',
  },
  armory_desk: {
    label: 'Open Armory',
    to: '/armory',
    description: 'Passes, rotation offers, challenges and Armory history.',
  },
  capsule_circle: {
    label: 'Container Bay',
    to: '/inventory/containers',
    description: 'Open cases and capsules from the Container Bay.',
  },
  craft_studio: {
    label: 'Inventory',
    to: '/inventory',
    description: 'Open Inventory to craft stickers and manage lockers.',
  },
}

export function serviceAction(service: string): ServiceAction {
  return (
    SERVICE_ACTIONS[service] ?? {
      label: humanizeKey(service),
      to: '/market',
      description: humanizeKey(service),
    }
  )
}

export function contactServiceActions(contact: Pick<Contact, 'services' | 'id'>): ServiceAction[] {
  const seen = new Set<string>()
  const actions: ServiceAction[] = []
  for (const service of contact.services) {
    const action = serviceAction(service)
    const key = `${action.label}:${action.to}`
    if (!seen.has(key)) {
      seen.add(key)
      actions.push(
        service === 'exchange_partner'
          ? { ...action, to: `/exchange?tab=trade&partner=contact_${contact.id}` }
          : action,
      )
    }
  }
  return actions
}

export function consignmentEligible(contact: Pick<Contact, 'id' | 'unlocked' | 'level'>): boolean {
  return (
    (contact.id === 'iris_chen' && contact.unlocked && contact.level >= 3) ||
    (contact.id === 'mira_okafor' && contact.unlocked && contact.level >= 4)
  )
}

export function contactPathLink(path: PathView, contactId: string): 'patron' | 'ally' | null {
  if (path.patrons.includes(contactId)) {
    return 'patron'
  }
  if (path.allies.includes(contactId)) {
    return 'ally'
  }
  return null
}

export function pathName(paths: PathView[], pathId: string): string {
  return paths.find((path) => path.id === pathId)?.name ?? humanizeKey(pathId)
}

