import { type ReactNode, useCallback, useEffect, useMemo, useState } from 'react'

import { readVaultCartRaw, writeVaultCart } from '../lib/storage'
import { VaultCartContext, type VaultCartContextValue } from './vaultCart'
import {
  addInstanceLine,
  addStackLine,
  cartEstimatedTotalCents,
  cartTotalUnits,
  normalizeStoredCart,
  removeCartLine,
  updateCartLineQty,
  type AddInstanceInput,
  type AddStackInput,
  type VaultCartLine,
} from '../lib/vaultCart'

/** Profile-scoped VAULT730 cart persisted in localStorage; prices revalidate server-side. */
export function VaultCartProvider({
  profileId,
  children,
}: {
  profileId: string
  children: ReactNode
}) {
  const [lines, setLines] = useState<VaultCartLine[]>(() =>
    normalizeStoredCart(readVaultCartRaw(profileId)),
  )
  const [loadedProfileId, setLoadedProfileId] = useState(profileId)

  if (loadedProfileId !== profileId) {
    setLoadedProfileId(profileId)
    setLines(normalizeStoredCart(readVaultCartRaw(profileId)))
  }

  useEffect(() => {
    writeVaultCart(profileId, lines)
  }, [profileId, lines])

  const addStack = useCallback((input: AddStackInput) => {
    setLines((current) => addStackLine(current, input))
  }, [])

  const addInstance = useCallback((input: AddInstanceInput) => {
    setLines((current) => addInstanceLine(current, input))
  }, [])

  const updateQty = useCallback(
    (lineId: string, qty: number, availableOverride?: number | null) => {
      setLines((current) => updateCartLineQty(current, lineId, qty, availableOverride))
    },
    [],
  )

  const remove = useCallback((lineId: string) => {
    setLines((current) => removeCartLine(current, lineId))
  }, [])

  const clear = useCallback(() => setLines([]), [])

  const value = useMemo<VaultCartContextValue>(
    () => ({
      lines,
      lineCount: lines.length,
      totalUnits: cartTotalUnits(lines),
      estimatedTotalCents: cartEstimatedTotalCents(lines),
      addStack,
      addInstance,
      updateQty,
      remove,
      clear,
    }),
    [lines, addStack, addInstance, updateQty, remove, clear],
  )

  return <VaultCartContext.Provider value={value}>{children}</VaultCartContext.Provider>
}
