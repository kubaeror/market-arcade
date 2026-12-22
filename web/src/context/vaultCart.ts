import { createContext, useContext } from 'react'

import type { AddInstanceInput, AddStackInput, VaultCartLine } from '../lib/vaultCart'

export interface VaultCartContextValue {
  lines: VaultCartLine[]
  lineCount: number
  totalUnits: number
  estimatedTotalCents: number
  addStack: (input: AddStackInput) => void
  addInstance: (input: AddInstanceInput) => void
  updateQty: (lineId: string, qty: number, availableOverride?: number | null) => void
  remove: (lineId: string) => void
  clear: () => void
}

export const VaultCartContext = createContext<VaultCartContextValue | null>(null)

export function useVaultCart(): VaultCartContextValue {
  const context = useContext(VaultCartContext)
  if (!context) {
    throw new Error('useVaultCart must be used inside VaultCartProvider')
  }
  return context
}
