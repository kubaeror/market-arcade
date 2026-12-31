import { Search } from 'lucide-react'

import type { AutoBuyFormState } from '../../lib/autoBuy'
import { FilterField, ToggleRow } from '../ui/Filters'
import { Button } from '../ui/Button'
import { AutoBuyLimitsSection } from './AutoBuyLimitsSection'
import { AutoBuyPredicatesSection } from './AutoBuyPredicatesSection'
import { AutoBuyTargetPicker } from './AutoBuyTargetPicker'
import { FIELD_CLASS, useAutoBuyRuleForm } from './useAutoBuyRuleForm'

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
  const {
    search,
    setSearch,
    debouncedSearch,
    patch,
    searching,
    results,
    targetLabel,
    chooseSku,
    chooseBase,
    baseOptions,
  } = useAutoBuyRuleForm({ form, onChange })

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
          <p className="mt-0.5 text-micro text-text3">
            Rules buy the cheapest qualifying Market ask on each tick until paused, expired or out of budget.
          </p>
        </div>
      </div>

      <section className="space-y-2.5" aria-label="Target and label">
        <div className="grid gap-2.5 sm:grid-cols-2">
          <FilterField label="Rule label">
            <input
              type="text"
              value={form.label}
              maxLength={80}
              onChange={(event) => patch({ label: event.target.value })}
              placeholder="e.g. Ruby Doppler sniper"
              aria-label="Rule label"
              className={FIELD_CLASS}
            />
          </FilterField>
          <div className="flex items-end pb-1.5">
            <ToggleRow
              label="Enabled (start buying)"
              checked={form.enabled}
              onChange={(enabled) => patch({ enabled })}
            />
          </div>
        </div>

        <AutoBuyTargetPicker
          form={form}
          targetLabel={targetLabel}
          search={search}
          onSearchChange={setSearch}
          debouncedSearch={debouncedSearch}
          searching={searching}
          results={results}
          baseOptions={baseOptions}
          onChooseSku={chooseSku}
          onChooseBase={chooseBase}
          patch={patch}
        />
      </section>

      <AutoBuyLimitsSection form={form} patch={patch} />

      <AutoBuyPredicatesSection form={form} patch={patch} />

      {formError && (
        <p role="alert" className="rounded-control border border-loss/40 bg-loss/10 px-2.5 py-1.5 text-micro text-loss">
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
