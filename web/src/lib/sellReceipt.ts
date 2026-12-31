import type { BuybackPreviewResponse, BuybackResultResponse } from '../api/types'
import type { SellCandidate } from './sell'
import { itemDisplayName } from './skuDisplay'

export interface SellReceiptLine {
  name: string
  qty: number
  totalCents: number | null
}

export function buildReceiptLines(
  result: BuybackResultResponse,
  candidates: SellCandidate[],
  preview: BuybackPreviewResponse | null,
): SellReceiptLine[] {
  const nameBySku = new Map<string, string>()
  for (const candidate of candidates) {
    if (candidate.name) {
      nameBySku.set(candidate.sku, candidate.name)
    }
  }
  const previewByInstance = new Map<
    string,
    { sku: string; name: string | null | undefined; totalCents: number }
  >()
  for (const line of preview?.lines ?? []) {
    if (line.display_name) {
      nameBySku.set(line.sku, line.display_name)
    }
    if (line.instance_id) {
      previewByInstance.set(line.instance_id, {
        sku: line.sku,
        name: line.display_name,
        totalCents: line.line_total_cents,
      })
    }
  }
  const entries = new Map<string, { name: string; qty: number; totalCents: number | null }>()
  for (const instanceId of result.sold_instances) {
    const candidate = candidates.find(
      (item) => item.kind === 'instance' && item.id === instanceId,
    )
    const previewLine = previewByInstance.get(instanceId)
    const sku = candidate?.sku ?? previewLine?.sku ?? ''
    if (!sku) {
      continue
    }
    const name =
      previewLine?.name ??
      candidate?.name ??
      nameBySku.get(sku) ??
      itemDisplayName({ sku })
    const existing = entries.get(sku) ?? { name, qty: 0, totalCents: 0 }
    existing.qty += 1
    if (previewLine) {
      existing.totalCents =
        existing.totalCents == null ? null : existing.totalCents + previewLine.totalCents
    } else {
      existing.totalCents = null
    }
    entries.set(sku, existing)
  }
  for (const stack of result.sold_stacks) {
    const name =
      nameBySku.get(stack.sku) ?? itemDisplayName({ sku: stack.sku })
    const existing = entries.get(stack.sku) ?? { name, qty: 0, totalCents: 0 }
    existing.qty += stack.qty
    existing.totalCents =
      existing.totalCents == null ? null : existing.totalCents + stack.total_cents
    entries.set(stack.sku, existing)
  }
  return [...entries.values()].map((entry) => ({
    name: entry.name,
    qty: entry.qty,
    totalCents: entry.totalCents,
  }))
}
