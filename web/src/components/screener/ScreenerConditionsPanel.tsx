import { Plus, RotateCcw, X } from 'lucide-react'

import type {
  ScreenerCondition,
  ScreenerConfig,
  ScreenerFieldId,
  ScreenerLogic,
  ScreenerOperator,
} from '../../lib/screener'
import { SCREENER_FIELDS, SCREENER_OPERATORS } from '../../lib/screener'
import { cn } from '../../lib/cn'
import { Button } from '../ui/Button'
import { Select } from '../ui/Select'
import { SCREENER_MAX_CONDITION_VALUE_LENGTH, SCREENER_MAX_CONDITIONS } from '../../lib/screenerRules'
import { conditionSummary } from './screenerHelpers'

export function ScreenerConditionsPanel({
  config,
  filteredCount,
  rowsCount,
  updateConfig,
  addCondition,
  updateCondition,
  removeCondition,
  resetConfig,
  validationError,
}: {
  config: ScreenerConfig
  filteredCount: number
  rowsCount: number
  updateConfig: (updater: (current: ScreenerConfig) => ScreenerConfig) => void
  addCondition: () => void
  updateCondition: (id: string, patch: Partial<ScreenerCondition>) => void
  removeCondition: (id: string) => void
  resetConfig: () => void
  validationError?: string | null
}) {
  return (
            <section className="panel-surface overflow-hidden">
              <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
                <div>
                  <h2 className="font-display text-sm font-semibold text-text">Conditions</h2>
                  <p className="text-[11px] text-text3">Combine filters with AND / OR</p>
                </div>
                <div className="inline-flex rounded-control border border-line bg-bg/50 p-0.5" role="group" aria-label="Condition logic">
                  {(['and', 'or'] as ScreenerLogic[]).map((logic) => (
                    <button
                      key={logic}
                      type="button"
                      aria-pressed={config.logic === logic}
                      onClick={() => updateConfig((current) => ({ ...current, logic }))}
                      className={cn(
                        'h-7 rounded-control px-2.5 font-display text-[11px] font-semibold uppercase transition-colors',
                        config.logic === logic ? 'bg-raised2 text-text' : 'text-text3 hover:text-text2',
                      )}
                    >
                      {logic}
                    </button>
                  ))}
                </div>
              </header>
              <div className="space-y-2.5 p-3.5">
                {config.conditions.length === 0 ? (
                  <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                    No conditions yet — all {rowsCount} SKUs are shown. Add a condition such as
                    spread ≥ 800 bps or intake = open.
                  </p>
                ) : (
                  config.conditions.map((condition, index) => {
                    const fieldDef = SCREENER_FIELDS.find((entry) => entry.id === condition.field)
                    return (
                      <div
                        key={condition.id}
                        className="rounded-card border border-line bg-bg/40 p-2.5"
                      >
                        <div className="flex items-center justify-between gap-2">
                          <span className="text-[10px] font-semibold tracking-wide text-text3 uppercase">
                            {config.logic === 'and' ? 'AND' : 'OR'} condition {index + 1}
                          </span>
                          <button
                            type="button"
                            aria-label={`Remove condition ${index + 1}`}
                            onClick={() => removeCondition(condition.id)}
                            className="rounded p-0.5 text-text3 hover:text-loss"
                          >
                            <X className="size-3.5" />
                          </button>
                        </div>
                        <div className="mt-2 grid gap-2 sm:grid-cols-[minmax(0,1.2fr)_76px_minmax(0,0.8fr)]">
                          <Select
                            value={condition.field}
                            onChange={(value) =>
                              updateCondition(condition.id, {
                                field: value as ScreenerFieldId,
                                op:
                                  SCREENER_FIELDS.find((entry) => entry.id === value)?.kind === 'text'
                                    ? 'contains'
                                    : 'gte',
                              })
                            }
                            size="sm"
                            options={SCREENER_FIELDS.map((entry) => ({
                              value: entry.id,
                              label: entry.label,
                            }))}
                            aria-label="Condition field"
                          />
                          <Select
                            value={condition.op}
                            onChange={(value) =>
                              updateCondition(condition.id, { op: value as ScreenerOperator })
                            }
                            size="sm"
                            options={SCREENER_OPERATORS.map((entry) => ({
                              value: entry.id,
                              label: entry.label,
                            }))}
                            aria-label="Condition operator"
                          />
                          <input
                            type="text"
                            value={condition.value}
                            maxLength={SCREENER_MAX_CONDITION_VALUE_LENGTH}
                            onChange={(event) =>
                              updateCondition(condition.id, { value: event.target.value })
                            }
                            placeholder={fieldDef?.unit ? fieldDef.unit : 'value'}
                            className="num h-8 w-full rounded-control border border-line bg-bg/70 px-2.5 text-xs text-text outline-none placeholder:text-text3 focus:border-lavender-dim/50"
                            aria-label={`Value for condition ${index + 1}`}
                          />
                        </div>
                        <p className="mt-1 text-[10px] text-text3">
                          {conditionSummary(condition)}
                          {fieldDef?.kind === 'number' && fieldDef.unit === 'bps'
                            ? ' (basis points; 800 bps = 8.00%)'
                            : ''}
                        </p>
                      </div>
                    )
                  })
                )}
                <div className="flex flex-wrap gap-2">
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={addCondition}
                    disabled={config.conditions.length >= SCREENER_MAX_CONDITIONS}
                    leftIcon={<Plus className="size-3.5" />}
                  >
                    Add condition
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={resetConfig}
                    leftIcon={<RotateCcw className="size-3.5" />}
                  >
                    Reset builder
                  </Button>
                </div>
                <div className="rounded-card border border-line bg-bg/35 px-3 py-2 text-[11px] text-text2">
                  Matches: <span className="num font-semibold text-text">{filteredCount}</span> of{' '}
                  <span className="num">{rowsCount}</span> SKUs
                  <span className="mt-1 block text-[10px] text-text3">
                    {config.conditions.length}/{SCREENER_MAX_CONDITIONS} conditions · values up to{' '}
                    {SCREENER_MAX_CONDITION_VALUE_LENGTH} chars
                  </span>
                </div>
                {validationError && (
                  <p role="alert" className="rounded-card border border-loss/30 bg-loss/8 px-3 py-2 text-[11px] text-loss">
                    {validationError}
                  </p>
                )}
              </div>
            </section>
  )
}
