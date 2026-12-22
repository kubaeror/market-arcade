import { api } from './client'
import type { VaultIntakeResponse } from './types'

/** Server cap for `/api/vault/intake` page size. */
export const VAULT_INTAKE_MAX_PAGE_SIZE = 500
/** Server cap for the number of unique `skus` filter ids per request. */
export const VAULT_INTAKE_SKU_CHUNK_SIZE = 100

function compareSku(a: { sku: string }, b: { sku: string }): number {
  return a.sku < b.sku ? -1 : a.sku > b.sku ? 1 : 0
}

/** Fetches every paginated Vault intake SKU row (bounded pages of 500). */
export async function fetchAllVaultIntake(): Promise<VaultIntakeResponse> {
  const first = await api.get<VaultIntakeResponse>('/vault/intake', {
    page: 1,
    per_page: VAULT_INTAKE_MAX_PAGE_SIZE,
  })
  if (first.total_pages <= 1) {
    return first
  }
  const pages = Array.from({ length: first.total_pages - 1 }, (_, index) => index + 2)
  const rest = await Promise.all(
    pages.map((page) =>
      api.get<VaultIntakeResponse>('/vault/intake', {
        page,
        per_page: first.per_page,
      }),
    ),
  )
  return {
    ...first,
    items: [...first.items, ...rest.flatMap((response) => response.items)],
  }
}

/** Fetches intake rows for specific SKUs, chunked into bounded requests. */
export async function fetchVaultIntakeForSkus(
  skus: string[],
): Promise<VaultIntakeResponse | null> {
  const unique = [...new Set(skus)].filter((sku) => sku.length > 0).sort()
  if (unique.length === 0) {
    return null
  }
  const chunks: string[][] = []
  for (let index = 0; index < unique.length; index += VAULT_INTAKE_SKU_CHUNK_SIZE) {
    chunks.push(unique.slice(index, index + VAULT_INTAKE_SKU_CHUNK_SIZE))
  }
  const responses = await Promise.all(
    chunks.map((chunk) =>
      api.get<VaultIntakeResponse>('/vault/intake', {
        page: 1,
        per_page: chunk.length,
        skus: chunk.join(','),
      }),
    ),
  )
  const first = responses[0]
  const items = responses.flatMap((response) => response.items).sort(compareSku)
  return {
    ...first,
    items,
    total: items.length,
    page: 1,
    per_page: unique.length,
    total_pages: 1,
  }
}
