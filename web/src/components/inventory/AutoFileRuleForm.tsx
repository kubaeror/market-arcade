import { Button } from '../ui/Button'
import { Select } from '../ui/Select'
import type { AutoFileFormState } from '../../lib/autoFile'
import {
  AUTO_FILE_CONTAINER_TYPES,
  AUTO_FILE_SOURCES,
} from '../../lib/autoFile'
import { sourceLabel } from '../../lib/inventory'
import { COLLECTION_OPTIONS, RARITY_OPTIONS } from '../../lib/catalogFacets'
import type { Category, InventoryLockerSummary } from '../../api/types'

export function AutoFileRuleForm({
  form,
  formError,
  creating,
  categories,
  lockers,
  onChange,
  onCancel,
  onCreate,
}: {
  form: AutoFileFormState
  formError: string | null
  creating: boolean
  categories: Category[]
  lockers: InventoryLockerSummary[]
  onChange: (form: AutoFileFormState) => void
  onCancel: () => void
  onCreate: () => void
}) {
  const patchForm = (patch: Partial<AutoFileFormState>) =>
    onChange({ ...form, ...patch })
  return (
            <div className="rounded-card border border-lavender/25 bg-lavender/[0.025] p-3">
              <h4 className="font-display text-sm font-semibold text-text">Add auto-file rule</h4>
              <p className="mt-0.5 text-[11px] text-text3">
                All supplied conditions must match (AND). At least one condition is required.
              </p>
              <div className="mt-3 grid gap-2.5 sm:grid-cols-2">
                <label className="block sm:col-span-2">
                  <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
                    Rule name (optional)
                  </span>
                  <input
                    type="text"
                    value={form.name}
                    maxLength={48}
                    onChange={(event) => patchForm({ name: event.target.value })}
                    placeholder="e.g. Stickers to Craft & Trade-Up"
                    aria-label="Rule name"
                    className="h-8 w-full rounded-control border border-line bg-bg/70 px-2.5 text-xs text-text outline-none focus:border-lavender/50"
                  />
                </label>
                <div>
                  <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
                    Target locker
                  </span>
                  <Select
                    aria-label="Target locker"
                    size="sm"
                    value={form.lockerId}
                    onChange={(value) => patchForm({ lockerId: value })}
                    placeholder="Pick locker"
                    options={lockers.map((locker) => ({
                      value: locker.id,
                      label: `${locker.name}${locker.is_main ? ' (Main)' : ''}`,
                    }))}
                  />
                </div>
                <div>
                  <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
                    Category
                  </span>
                  <Select
                    aria-label="Condition category"
                    size="sm"
                    value={form.category}
                    onChange={(value) => patchForm({ category: value })}
                    options={[
                      { value: '', label: 'Any category' },
                      ...[...categories]
                        .sort((a, b) => a.order - b.order)
                        .map((category) => ({ value: category.id, label: category.name })),
                    ]}
                  />
                </div>
                <div>
                  <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
                    Rarity
                  </span>
                  <Select
                    aria-label="Condition rarity"
                    size="sm"
                    value={form.rarity}
                    onChange={(value) => patchForm({ rarity: value })}
                    options={[
                      { value: '', label: 'Any rarity' },
                      ...RARITY_OPTIONS.map((option) => ({ value: option.value, label: option.label })),
                    ]}
                  />
                </div>
                <div>
                  <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
                    Collection
                  </span>
                  <Select
                    aria-label="Condition collection"
                    size="sm"
                    value={form.collection}
                    onChange={(value) => patchForm({ collection: value })}
                    options={[
                      { value: '', label: 'Any collection' },
                      ...COLLECTION_OPTIONS.map((option) => ({
                        value: option.value,
                        label: option.label,
                      })),
                    ]}
                  />
                </div>
                <div>
                  <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
                    Container type
                  </span>
                  <Select
                    aria-label="Condition container type"
                    size="sm"
                    value={form.containerType}
                    onChange={(value) => patchForm({ containerType: value })}
                    options={[{ value: '', label: 'Any container type' }, ...AUTO_FILE_CONTAINER_TYPES]}
                  />
                </div>
                <div>
                  <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
                    Source
                  </span>
                  <Select
                    aria-label="Condition source"
                    size="sm"
                    value={form.source}
                    onChange={(value) => patchForm({ source: value })}
                    options={[
                      { value: '', label: 'Any source' },
                      ...AUTO_FILE_SOURCES.map((source) => ({
                        value: source,
                        label: sourceLabel(source),
                      })),
                    ]}
                  />
                </div>
                <div>
                  <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
                    Tag
                  </span>
                  <input
                    type="text"
                    value={form.tag}
                    maxLength={48}
                    onChange={(event) => patchForm({ tag: event.target.value })}
                    placeholder="e.g. stickers"
                    aria-label="Condition tag"
                    className="h-8 w-full rounded-control border border-line bg-bg/70 px-2.5 text-xs text-text outline-none focus:border-lavender/50"
                  />
                </div>
                <div>
                  <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
                    Min unit value (USD)
                  </span>
                  <input
                    type="text"
                    inputMode="decimal"
                    value={form.minValueDollars}
                    onChange={(event) => patchForm({ minValueDollars: event.target.value })}
                    placeholder="50.00"
                    aria-label="Condition minimum unit value in USD"
                    className="num h-8 w-full rounded-control border border-line bg-bg/70 px-2.5 text-xs text-text outline-none focus:border-lavender/50"
                  />
                </div>
                <div>
                  <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
                    Armory
                  </span>
                  <Select
                    aria-label="Condition armory source"
                    size="sm"
                    value={form.armory}
                    onChange={(value) =>
                      patchForm({ armory: value as AutoFileFormState['armory'] })
                    }
                    options={[
                      { value: '', label: 'Any acquisition' },
                      { value: 'true', label: 'Armory acquisitions only' },
                      { value: 'false', label: 'Non-Armory acquisitions only' },
                    ]}
                  />
                </div>
              </div>
              {formError && (
                <p role="alert" className="mt-2 text-[11px] text-loss">
                  {formError}
                </p>
              )}
              <div className="mt-3 flex justify-end gap-2">
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={onCancel}
                  disabled={creating}
                >
                  Cancel
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  onClick={() => void onCreate()}
                  loading={creating}
                  disabled={!form.lockerId}
                >
                  Save rule
                </Button>
              </div>
            </div>
  )
}
