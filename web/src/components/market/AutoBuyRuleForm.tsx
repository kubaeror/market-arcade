import { useMemo, useState, type ReactNode } from 'react'
import { Search } from 'lucide-react'

import { marketApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'
import { useQuery } from '@tanstack/react-query'
import type { MarketItemSummary } from '../../api/types'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import {
  AUTO_BUY_EDITIONS,
  AUTO_BUY_MAX_EXPIRY_HOURS,
  AUTO_BUY_PATTERN_TIERS,
  AUTO_BUY_WEARS,
  type AutoBuyFormState,
} from '../../lib/autoBuy'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { filterTradableItems } from '../../lib/tradability'
import { StickerSkuPicker } from '../ui/StickerSkuPicker'
import { Button } from '../ui/Button'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'

const FIELD_CLASS =
  'h-8 w-full rounded-control border border-line bg-bg/70 px-2.5 text-xs text-text outline-none focus:border-lavender/50'

function Field({
  label,
  hint,
  children,
}: {
  label: string
  hint?: string
  children: ReactNode
}) {
  return (
    <label className="block">
      <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
        {label}
      </span>
      {children}
      {hint && <span className="mt-1 block text-[10px] text-text3">{hint}</span>}
    </label>
  )
}

function Toggle({
  label,
  checked,
  onChange,
}: {
  label: string
  checked: boolean
  onChange: (value: boolean) => void
}) {
  return (
    <label className="inline-flex items-center gap-1.5 text-[11px] text-text2">
      <input
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
        className="size-3.5 accent-[var(--color-lavender,#b9a7ff)]"
      />
      {label}
    </label>
  )
}

export function AutoBuyRuleForm({
  form,
  formError,
  submitting,
  editing,
  onChange,
  onCancel,
  onSubmit,
}: {
  form: AutoBuyFormState
  formError: string | null
  submitting: boolean
  editing: boolean
  onChange: (form: AutoBuyFormState) => void
  onCancel: () => void
  onSubmit: () => void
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
    form.targetLabel ||
    (lookupItem ? itemDisplayName({ name: lookupItem.name, base_name: lookupItem.base_name, sku: lookupItem.sku }) : '') ||
    form.sku ||
    form.baseId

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

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault()
        onSubmit()
      }}
      className="space-y-4 rounded-card border border-lavender/25 bg-lavender/[0.025] p-3.5"
      aria-label={editing ? 'Edit auto-buy rule' : 'Create auto-buy rule'}
    >
      <div className="flex items-center justify-between gap-2">
        <div>
          <h3 className="font-display text-sm font-semibold text-text">
            {editing ? 'Edit sniper rule' : 'New sniper rule'}
          </h3>
          <p className="mt-0.5 text-[11px] text-text3">
            Rules buy the cheapest qualifying Market ask on each tick until paused, expired or out of budget.
          </p>
        </div>
      </div>

      <section className="space-y-2.5" aria-label="Target and label">
        <div className="grid gap-2.5 sm:grid-cols-2">
          <Field label="Rule label">
            <input
              type="text"
              value={form.label}
              maxLength={80}
              onChange={(event) => patch({ label: event.target.value })}
              placeholder="e.g. Ruby Doppler sniper"
              aria-label="Rule label"
              className={FIELD_CLASS}
            />
          </Field>
          <div className="flex items-end pb-1.5">
            <Toggle
              label="Enabled (start buying)"
              checked={form.enabled}
              onChange={(enabled) => patch({ enabled })}
            />
          </div>
        </div>

        <div className="rounded-control border border-line bg-canvas/40 p-2.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-[10px] tracking-wide text-text3 uppercase">Target</span>
            <div role="group" aria-label="Target type" className="inline-flex rounded-control border border-line bg-bg/60 p-0.5">
              {(['sku', 'base'] as const).map((mode) => (
                <button
                  key={mode}
                  type="button"
                  aria-pressed={form.selectorMode === mode}
                  onClick={() => patch({ selectorMode: mode })}
                  className={`rounded-md px-2 py-1 text-[11px] transition-colors ${
                    form.selectorMode === mode
                      ? 'bg-purple/25 text-lavender'
                      : 'text-text3 hover:text-text'
                  }`}
                >
                  {mode === 'sku' ? 'Exact SKU' : 'Base item (all variants)'}
                </button>
              ))}
            </div>
          </div>
          <p className="mt-2 text-xs font-medium text-text" aria-live="polite">
            {targetLabel ? targetLabel : 'No target selected yet'}
          </p>
          {form.selectorMode === 'sku' && form.sku && (
            <p className="mt-0.5 text-[10px] text-text3">Exact variant match</p>
          )}
          {form.selectorMode === 'base' && form.baseId && (
            <p className="mt-0.5 text-[10px] text-text3">Every wear/edition variant of this base</p>
          )}
          <div className="mt-2">
            <SearchInput
              value={search}
              onChange={setSearch}
              inputSize="sm"
              aria-label={
                form.selectorMode === 'sku'
                  ? 'Search SKU to target'
                  : 'Search base item to target'
              }
              placeholder={
                form.selectorMode === 'sku'
                  ? 'Search a skin, sticker or item name…'
                  : 'Search a base item name…'
              }
            />
          </div>
          {debouncedSearch.length >= 2 && (
            <div className="mt-2 max-h-44 space-y-1 overflow-y-auto" role="listbox" aria-label="Target search results">
              {itemsQuery.isFetching && results.length === 0 ? (
                <p className="px-1 py-1.5 text-[11px] text-text3">Searching…</p>
              ) : results.length === 0 ? (
                <p className="px-1 py-1.5 text-[11px] text-text3">No matching items.</p>
              ) : form.selectorMode === 'sku' ? (
                results.map((item) => {
                  const name = itemDisplayName({
                    name: item.name,
                    base_name: item.base_name,
                    sku: item.sku,
                  })
                  const selected = form.sku === item.sku
                  return (
                    <button
                      key={item.sku}
                      type="button"
                      role="option"
                      aria-selected={selected}
                      onClick={() => chooseSku(item)}
                      className="flex w-full items-center justify-between gap-2 rounded-md border border-transparent px-2 py-1.5 text-left text-xs text-text2 hover:border-lavender/30 hover:bg-lavender/10"
                    >
                      <span className="min-w-0 truncate">{name}</span>
                      <span className="shrink-0 text-[10px] text-text3">
                        {item.best_ask_cents != null ? `ask ${formatUsd(item.best_ask_cents)}` : 'no ask'}
                      </span>
                    </button>
                  )
                })
              ) : (
                [...baseOptions.entries()].map(([baseId, baseName]) => (
                  <button
                    key={baseId}
                    type="button"
                    role="option"
                    aria-selected={form.baseId === baseId}
                    onClick={() => chooseBase(baseId, baseName)}
                    className="flex w-full items-center justify-between gap-2 rounded-md border border-transparent px-2 py-1.5 text-left text-xs text-text2 hover:border-lavender/30 hover:bg-lavender/10"
                  >
                    <span className="min-w-0 truncate">{baseName}</span>
                    <span className="shrink-0 text-[10px] text-text3">all variants</span>
                  </button>
                ))
              )}
            </div>
          )}
        </div>
      </section>

      <section className="grid gap-2.5 sm:grid-cols-2" aria-label="Price and limits">
        <Field label="Max unit price (USD)" hint="Never pay above this ask price.">
          <input
            type="number"
            min="0"
            step="0.01"
            inputMode="decimal"
            value={form.maxUnitPriceDollars}
            onChange={(event) => patch({ maxUnitPriceDollars: event.target.value })}
            placeholder="e.g. 125.00"
            aria-label="Max unit price in USD"
            className={FIELD_CLASS}
          />
        </Field>
        <Field label="Total budget (USD)" hint="Hard cap on total spent by this rule.">
          <input
            type="number"
            min="0"
            step="0.01"
            inputMode="decimal"
            value={form.budgetDollars}
            onChange={(event) => patch({ budgetDollars: event.target.value })}
            placeholder="e.g. 500.00"
            aria-label="Total budget in USD"
            className={FIELD_CLASS}
          />
        </Field>
        <Field label="Min discount vs reference (%)" hint="Leave blank for no discount floor.">
          <input
            type="number"
            min="0"
            max="90"
            step="0.01"
            inputMode="decimal"
            value={form.minDiscountPercent}
            onChange={(event) => patch({ minDiscountPercent: event.target.value })}
            placeholder="e.g. 5"
            aria-label="Minimum discount percent"
            className={FIELD_CLASS}
          />
        </Field>
        <Field label="Max qty per fill" hint="Unique items always fill 1; stacks can buy more.">
          <input
            type="number"
            min="1"
            max="1000"
            step="1"
            inputMode="numeric"
            value={form.maxQtyPerFill}
            onChange={(event) => patch({ maxQtyPerFill: event.target.value })}
            aria-label="Max quantity per fill"
            className={FIELD_CLASS}
          />
        </Field>
        <Field label="Total quantity">
          <input
            type="number"
            min="1"
            max="1000000"
            step="1"
            inputMode="numeric"
            value={form.totalQty}
            onChange={(event) => patch({ totalQty: event.target.value })}
            aria-label="Total quantity cap"
            className={FIELD_CLASS}
          />
        </Field>
        <Field label="Cooldown (minutes)" hint="Minimum game time between buys.">
          <input
            type="number"
            min="0"
            max="10080"
            step="1"
            inputMode="numeric"
            value={form.cooldownMinutes}
            onChange={(event) => patch({ cooldownMinutes: event.target.value })}
            aria-label="Cooldown in minutes"
            className={FIELD_CLASS}
          />
        </Field>
        <Field label="Expires in (hours)" hint={`Optional, max ${AUTO_BUY_MAX_EXPIRY_HOURS}h.`}>
          <input
            type="number"
            min="0"
            max={AUTO_BUY_MAX_EXPIRY_HOURS}
            step="0.25"
            inputMode="decimal"
            value={form.expiresHours}
            onChange={(event) => patch({ expiresHours: event.target.value })}
            placeholder="Never"
            aria-label="Expires in hours"
            className={FIELD_CLASS}
          />
        </Field>
      </section>

      <section className="space-y-2.5" aria-label="Instance predicates">
        <h4 className="text-[10px] tracking-wide text-text3 uppercase">Instance predicates (optional)</h4>
        <div className="grid gap-2.5 sm:grid-cols-3">
          <Field label="Wear">
            <Select
              aria-label="Required wear"
              size="sm"
              value={form.wear}
              onChange={(wear) => patch({ wear })}
              options={[
                { value: '', label: 'Any wear' },
                ...AUTO_BUY_WEARS.map((option) => ({ ...option })),
              ]}
            />
          </Field>
          <Field label="Edition">
            <Select
              aria-label="Required edition"
              size="sm"
              value={form.edition}
              onChange={(edition) => patch({ edition })}
              options={[
                { value: '', label: 'Any edition' },
                ...AUTO_BUY_EDITIONS.map((option) => ({ ...option })),
              ]}
            />
          </Field>
          <Field label="Pattern tier">
            <Select
              aria-label="Required pattern tier"
              size="sm"
              value={form.patternTier}
              onChange={(patternTier) => patch({ patternTier })}
              options={[
                { value: '', label: 'Any pattern tier' },
                ...AUTO_BUY_PATTERN_TIERS.map((option) => ({ ...option })),
              ]}
            />
          </Field>
          <Field label="Min float" hint="0–1 decimal, e.g. 0.01.">
            <input
              type="number"
              min="0"
              max="1"
              step="0.0001"
              inputMode="decimal"
              value={form.floatMin}
              onChange={(event) => patch({ floatMin: event.target.value })}
              aria-label="Minimum float"
              className={FIELD_CLASS}
            />
          </Field>
          <Field label="Max float">
            <input
              type="number"
              min="0"
              max="1"
              step="0.0001"
              inputMode="decimal"
              value={form.floatMax}
              onChange={(event) => patch({ floatMax: event.target.value })}
              aria-label="Maximum float"
              className={FIELD_CLASS}
            />
          </Field>
          <Field label="Top float %" hint="e.g. 1 = lowest 1% float.">
            <input
              type="number"
              min="0"
              max="100"
              step="0.01"
              inputMode="decimal"
              value={form.floatPercentilePercent}
              onChange={(event) => patch({ floatPercentilePercent: event.target.value })}
              aria-label="Float percentile maximum percent"
              className={FIELD_CLASS}
            />
          </Field>
          <Field label="Pattern phase / label">
            <input
              type="text"
              maxLength={40}
              value={form.phase}
              onChange={(event) => patch({ phase: event.target.value })}
              placeholder="e.g. Ruby, Phase 2"
              aria-label="Pattern phase label"
              className={FIELD_CLASS}
            />
          </Field>
          <Field label="Min stickers">
            <input
              type="number"
              min="0"
              max="4"
              step="1"
              inputMode="numeric"
              value={form.minStickers}
              onChange={(event) => patch({ minStickers: event.target.value })}
              aria-label="Minimum stickers"
              className={FIELD_CLASS}
            />
          </Field>
          <Field label="Max stickers">
            <input
              type="number"
              min="0"
              max="4"
              step="1"
              inputMode="numeric"
              value={form.maxStickers}
              onChange={(event) => patch({ maxStickers: event.target.value })}
              aria-label="Maximum stickers"
              className={FIELD_CLASS}
            />
          </Field>
        </div>
        <div className="grid gap-2.5 sm:grid-cols-[1fr_180px]">
          <div className="block">
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
              Required sticker
            </span>
            <StickerSkuPicker
              value={form.requiredStickerSku}
              onChange={(requiredStickerSku) => patch({ requiredStickerSku })}
              ariaLabel="Required sticker"
              placeholder="Search stickers by name…"
            />
            <span className="mt-1 block text-[10px] text-text3">
              Sticker that must be applied to the instance.
            </span>
          </div>
          <Field label="Required sticker slot" hint="Optional 0–3.">
            <input
              type="number"
              min="0"
              max="3"
              step="1"
              inputMode="numeric"
              value={form.requiredStickerSlot}
              onChange={(event) => patch({ requiredStickerSlot: event.target.value })}
              aria-label="Required sticker slot"
              className={FIELD_CLASS}
            />
          </Field>
        </div>
        <div className="flex flex-wrap gap-x-4 gap-y-1.5">
          <Toggle
            label="Certified only"
            checked={form.certifiedOnly}
            onChange={(certifiedOnly) => patch({ certifiedOnly })}
          />
          <Toggle
            label="Featured only"
            checked={form.featuredOnly}
            onChange={(featuredOnly) => patch({ featuredOnly })}
          />
          <Toggle
            label="Crafted only"
            checked={form.craftedOnly}
            onChange={(craftedOnly) => patch({ craftedOnly })}
          />
        </div>
      </section>

      {formError && (
        <p role="alert" className="rounded-control border border-loss/40 bg-loss/10 px-2.5 py-1.5 text-[11px] text-loss">
          {formError}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button variant="ghost" size="sm" onClick={onCancel} disabled={submitting}>
          Cancel
        </Button>
        <Button
          type="submit"
          variant="primary"
          size="sm"
          loading={submitting}
          leftIcon={<Search className="size-3.5" aria-hidden />}
        >
          {editing ? 'Save changes' : 'Create rule'}
        </Button>
      </div>
    </form>
  )
}
