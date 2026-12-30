import type { StackLine } from '../../api/types'
import type { ItemSelection } from '../../lib/items'

export function stackUnitCount(stacks: StackLine[]): number {
  return stacks.reduce((total, line) => total + line.qty, 0)
}

export type TradableMatch = {
  kind: string
  sku: string
  instance_id?: string | null
  qty: number
}

/** Deterministically selects matching units up to the wanted ad's remaining cap. */
export function buildMaxMatchingSelection(matches: TradableMatch[], budget: number): ItemSelection {
  const instances: string[] = []
  const stacks: StackLine[] = []
  let remaining = Math.max(0, budget)
  for (const match of matches) {
    if (remaining <= 0) {
      break
    }
    if (match.kind === 'instance' && match.instance_id) {
      instances.push(match.instance_id)
      remaining -= 1
    } else if (match.kind === 'stack') {
      const take = Math.min(match.qty, remaining)
      if (take > 0) {
        stacks.push({ sku: match.sku, qty: take })
        remaining -= take
      }
    }
  }
  return { instances, stacks }
}
