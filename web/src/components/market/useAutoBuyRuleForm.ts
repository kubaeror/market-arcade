import { useMemo, useState } from 'react'
import { useQuery } from '@tanstack/react-query'

import { marketApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'
import type { MarketItemSummary } from '../../api/types'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import type { AutoBuyFormState } from '../../lib/autoBuy'
import { itemDisplayName } from '../../lib/skuDisplay'
import { filterTradableItems } from '../../lib/tradability'

export const FIELD_CLASS =
  'h-8 w-full rounded-control border border-line bg-bg/70 px-2.5 text-xs text-text outline-none focus:border-lavender/50'

export function useAutoBuyRuleForm({
  form,
  onChange,
}: {
  form: AutoBuyFormState
  onChange: (form: AutoBuyFormState) => void
}) {
  const [search, setSearch] = useState('')
  const debouncedSearch = useDebouncedValue(search.trim(), 250)
  const patch = (value: Partial<AutoBuyFormState>) => onChange({ ...form, ...value })
  const itemsQuery = useQuery({
    queryKey: queryKeys.market.items({
      search: debouncedSearch,
      page: 1,
      per_page: 8,
    }),
    queryFn: () => marketApi.items({ search: debouncedSearch, page: 1, per_page: 8 }),
    enabled: debouncedSearch.length >= 2,
    staleTime: 15_000,
  })
  const lookup = useSkuLookup(form.sku ? [form.sku] : [], undefined, Boolean(form.sku))
  const lookupItem = form.sku ? lookup.get(form.sku) : undefined
  const results = useMemo(
    () => filterTradableItems(itemsQuery.data?.items ?? []),
    [itemsQuery.data?.items],
  )
  const targetLabel =
    (lookupItem
      ? itemDisplayName({ name: lookupItem.name, base_name: lookupItem.base_name, sku: lookupItem.sku })
      : '') ||
    form.targetLabel ||
    (form.sku ? 'Loading target…' : form.baseId ? 'All variants · Loading item…' : '')

  const chooseSku = (item: MarketItemSummary) => {
    patch({
      selectorMode: 'sku',
      sku: item.sku,
      baseId: '',
      targetLabel: itemDisplayName({
        name: item.name,
        base_name: item.base_name,
        sku: item.sku,
      }),
    })
    setSearch('')
  }

  const chooseBase = (baseId: string, baseName: string) => {
    patch({
      selectorMode: 'base',
      baseId,
      sku: '',
      targetLabel: `All variants · ${baseName}`,
    })
    setSearch('')
  }

  const baseOptions = new Map<string, string>()
  for (const item of results) {
    if (!baseOptions.has(item.base_id)) {
      baseOptions.set(item.base_id, item.base_name)
    }
  }

  return {
    search,
    setSearch,
    debouncedSearch,
    patch,
    searching: itemsQuery.isFetching,
    results,
    targetLabel,
    chooseSku,
    chooseBase,
    baseOptions,
  }
}
