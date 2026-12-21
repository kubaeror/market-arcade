import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useState } from 'react'

import type { BasketLeg } from '../api/types'
import { readJson, writeJson } from '../lib/storage'

export interface BasketItem {
  id: string
  sku: string
  name: string
  image: string
  rarityColor: string
  leg: BasketLeg
  addedAt: number
}

interface BasketContextValue {
  items: BasketItem[]
  count: number
  addItem: (meta: Omit<BasketItem, 'id' | 'addedAt' | 'leg'>, leg: BasketLeg) => void
  removeItem: (id: string) => void
  clear: () => void
}

const BasketContext = createContext<BasketContextValue | null>(null)

function normalizeLeg(leg: BasketLeg): BasketLeg {
  return {
    kind: leg.kind,
    side: leg.side,
    sku: leg.sku,
    price_cents: leg.price_cents ?? undefined,
    qty: leg.qty,
    tip_qty: leg.tip_qty ?? undefined,
    instance_ids: leg.instance_ids ?? undefined,
    max_price_per_unit_cents: leg.max_price_per_unit_cents ?? undefined,
    min_price_per_unit_cents: leg.min_price_per_unit_cents ?? undefined,
    ladder: leg.ladder,
    order_id: leg.order_id,
    ladder_id: leg.ladder_id,
  }
}

function legsEqual(a: BasketLeg, b: BasketLeg): boolean {
  return (
    a.kind === b.kind &&
    a.side === b.side &&
    a.sku === b.sku &&
    (a.price_cents ?? null) === (b.price_cents ?? null) &&
    (a.max_price_per_unit_cents ?? null) === (b.max_price_per_unit_cents ?? null) &&
    (a.min_price_per_unit_cents ?? null) === (b.min_price_per_unit_cents ?? null) &&
    (a.kind === 'limit' || a.kind === 'market' || a.kind === 'iceberg')
  )
}

/** Profile-scoped Market basket persisted in localStorage (§6.5). */
export function BasketProvider({ profileId, children }: { profileId: string; children: ReactNode }) {
  const storageKey = `vault_basket_${profileId}`
  const [items, setItems] = useState<BasketItem[]>(() => readJson<BasketItem[]>(storageKey, []))
  const [loadedKey, setLoadedKey] = useState(storageKey)

  if (loadedKey !== storageKey) {
    setLoadedKey(storageKey)
    setItems(readJson<BasketItem[]>(storageKey, []))
  }

  useEffect(() => {
    writeJson(storageKey, items)
  }, [storageKey, items])

  const addItem = useCallback((meta: Omit<BasketItem, 'id' | 'addedAt' | 'leg'>, leg: BasketLeg) => {
    const cleanLeg = normalizeLeg(leg)
    setItems((current) => {
      if (current.length >= 10) {
        return current
      }
      const existingIndex = current.findIndex(
        (item) =>
          item.sku === cleanLeg.sku &&
          legsEqual(item.leg, cleanLeg) &&
          (cleanLeg.kind === 'limit' || cleanLeg.kind === 'market'),
      )
      if (existingIndex >= 0) {
        // Merge quantities for matching simple order legs (keep tip ratio for iceberg simple).
        const existing = current[existingIndex]
        const mergedQty = (existing.leg.qty ?? 0) + (cleanLeg.qty ?? 0)
        const next = [...current]
        next[existingIndex] = {
          ...existing,
          leg: { ...existing.leg, qty: mergedQty },
        }
        return next
      }
      return [
        ...current,
        {
          ...meta,
          leg: cleanLeg,
          id: `leg_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`,
          addedAt: Date.now(),
        },
      ]
    })
  }, [])

  const removeItem = useCallback((id: string) => {
    setItems((current) => current.filter((item) => item.id !== id))
  }, [])

  const clear = useCallback(() => setItems([]), [])

  const value = useMemo<BasketContextValue>(
    () => ({ items, count: items.length, addItem, removeItem, clear }),
    [items, addItem, removeItem, clear],
  )

  return <BasketContext.Provider value={value}>{children}</BasketContext.Provider>
}

export function useBasket(): BasketContextValue {
  const context = useContext(BasketContext)
  if (!context) {
    throw new Error('useBasket must be used inside BasketProvider')
  }
  return context
}
