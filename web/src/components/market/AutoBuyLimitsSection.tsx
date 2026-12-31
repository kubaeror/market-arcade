import { AUTO_BUY_MAX_EXPIRY_HOURS, type AutoBuyFormState } from '../../lib/autoBuy'
import { FilterField } from '../ui/Filters'
import { FIELD_CLASS } from './useAutoBuyRuleForm'

export function AutoBuyLimitsSection({
  form,
  patch,
}: {
  form: AutoBuyFormState
  patch: (value: Partial<AutoBuyFormState>) => void
}) {
  return (
    <section className="grid gap-2.5 sm:grid-cols-2" aria-label="Price and limits">
      <FilterField label="Max unit price (USD)" hint="Never pay above this ask price.">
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
      </FilterField>
      <FilterField label="Total budget (USD)" hint="Hard cap on total spent by this rule.">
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
      </FilterField>
      <FilterField label="Min discount vs reference (%)" hint="Leave blank for no discount floor.">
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
      </FilterField>
      <FilterField label="Max qty per fill" hint="Unique items always fill 1; stacks can buy more.">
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
      </FilterField>
      <FilterField label="Total quantity">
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
      </FilterField>
      <FilterField label="Cooldown (minutes)" hint="Minimum game time between buys.">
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
      </FilterField>
      <FilterField label="Expires in (hours)" hint={`Optional, max ${AUTO_BUY_MAX_EXPIRY_HOURS}h.`}>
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
      </FilterField>
    </section>
  )
}
