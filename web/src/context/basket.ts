import { createContext, useContext } from 'react'

import type { BasketLeg } from '../api/types'

export interface BasketItem {
  id: string
  sku: string
  name: string
  image: string
  rarityColor: string
  leg: BasketLeg
  addedAt: number
}

export interface BasketContextValue {
  items: BasketItem[]
  count: number
  addItem: (meta: Omit<BasketItem, 'id' | 'addedAt' | 'leg'>, leg: BasketLeg) => void
  removeItem: (id: string) => void
  clear: () => void
}

export const BasketContext = createContext<BasketContextValue | null>(null)

export function useBasket(): BasketContextValue {
  const context = useContext(BasketContext)
  if (!context) {
    throw new Error('useBasket must be used inside BasketProvider')
  }
  return context
}
