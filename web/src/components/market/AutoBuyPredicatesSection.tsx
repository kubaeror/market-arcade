import {
  AUTO_BUY_EDITIONS,
  AUTO_BUY_PATTERN_TIERS,
  AUTO_BUY_WEARS,
  type AutoBuyFormState,
} from '../../lib/autoBuy'
import { FilterField, ToggleRow } from '../ui/Filters'
import { StickerSkuPicker } from '../ui/StickerSkuPicker'
import { Select } from '../ui/Select'
import { FIELD_CLASS } from './useAutoBuyRuleForm'

export function AutoBuyPredicatesSection({
  form,
  patch,
}: {
  form: AutoBuyFormState
  patch: (value: Partial<AutoBuyFormState>) => void
}) {
  return (
    <section className="space-y-2.5" aria-label="Instance predicates">
      <h4 className="text-micro tracking-wide text-text3 uppercase">Instance predicates (optional)</h4>
      <div className="grid gap-2.5 sm:grid-cols-3">
        <FilterField label="Wear">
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
        </FilterField>
        <FilterField label="Edition">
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
        </FilterField>
        <FilterField label="Pattern tier">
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
        </FilterField>
        <FilterField label="Min float" hint="0–1 decimal, e.g. 0.01.">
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
        </FilterField>
        <FilterField label="Max float">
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
        </FilterField>
        <FilterField label="Top float %" hint="e.g. 1 = lowest 1% float.">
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
        </FilterField>
        <FilterField label="Pattern phase / label">
          <input
            type="text"
            maxLength={40}
            value={form.phase}
            onChange={(event) => patch({ phase: event.target.value })}
            placeholder="e.g. Ruby, Phase 2"
            aria-label="Pattern phase label"
            className={FIELD_CLASS}
          />
        </FilterField>
        <FilterField label="Min stickers">
          <input
            type="number"
            min="0"
            max="5"
            step="1"
            inputMode="numeric"
            value={form.minStickers}
            onChange={(event) => patch({ minStickers: event.target.value })}
            aria-label="Minimum stickers"
            className={FIELD_CLASS}
          />
        </FilterField>
        <FilterField label="Max stickers">
          <input
            type="number"
            min="0"
            max="5"
            step="1"
            inputMode="numeric"
            value={form.maxStickers}
            onChange={(event) => patch({ maxStickers: event.target.value })}
            aria-label="Maximum stickers"
            className={FIELD_CLASS}
          />
        </FilterField>
      </div>
      <div className="grid gap-2.5 sm:grid-cols-[1fr_180px]">
        <div className="block">
          <span className="mb-1 block text-micro tracking-wide text-text3 uppercase">
            Required sticker
          </span>
          <StickerSkuPicker
            value={form.requiredStickerSku}
            onChange={(requiredStickerSku) => patch({ requiredStickerSku })}
            ariaLabel="Required sticker"
            placeholder="Search stickers by name…"
          />
          <span className="mt-1 block text-micro text-text3">
            Sticker that must be applied to the instance.
          </span>
        </div>
        <FilterField label="Required sticker slot" hint="Optional 0–4.">
          <input
            type="number"
            min="0"
            max="4"
            step="1"
            inputMode="numeric"
            value={form.requiredStickerSlot}
            onChange={(event) => patch({ requiredStickerSlot: event.target.value })}
            aria-label="Required sticker slot"
            className={FIELD_CLASS}
          />
        </FilterField>
      </div>
      <div className="flex flex-wrap gap-x-4 gap-y-1.5">
        <ToggleRow
          label="Certified only"
          checked={form.certifiedOnly}
          onChange={(certifiedOnly) => patch({ certifiedOnly })}
        />
        <ToggleRow
          label="Featured only"
          checked={form.featuredOnly}
          onChange={(featuredOnly) => patch({ featuredOnly })}
        />
        <ToggleRow
          label="Crafted only"
          checked={form.craftedOnly}
          onChange={(craftedOnly) => patch({ craftedOnly })}
        />
      </div>
    </section>
  )
}
