import { Play, Save, Trash2 } from 'lucide-react'

import { formatUsd } from '../../lib/format'
import { resolveSkuName, type SkuNameSource } from '../../lib/itemNames'
import type { BasketTemplate, BasketTemplateLeg } from '../../lib/bulkPresets'
import { Button } from '../ui/Button'
import type { TemplateRunSummary } from './useBulkImportExport'

export function BulkImportExportTemplates({
  names,
  templates,
  currentTemplateLegs,
  onSaveTemplate,
  onDeleteTemplate,
  onRunTemplate,
  templateBusy,
  errorText,
  templateActionError,
  templateName,
  onTemplateNameChange,
  savingTemplate,
  confirmTemplateId,
  confirmChecked,
  onConfirmCheckedChange,
  runningTemplateId,
  runResult,
  loadedTemplateName,
  onSave,
  onDelete,
  onLoad,
  onConfirmRun,
  onToggleRunConfirm,
  onCancelRunConfirm,
}: {
  names?: SkuNameSource
  templates: BasketTemplate[]
  currentTemplateLegs?: BasketTemplateLeg[]
  onSaveTemplate?: (name: string) => Promise<void>
  onDeleteTemplate?: (template: BasketTemplate) => Promise<void>
  onRunTemplate?: (template: BasketTemplate) => Promise<TemplateRunSummary>
  templateBusy: boolean
  errorText: string | null
  templateActionError: string | null
  templateName: string
  onTemplateNameChange: (value: string) => void
  savingTemplate: boolean
  confirmTemplateId: string | null
  confirmChecked: boolean
  onConfirmCheckedChange: (checked: boolean) => void
  runningTemplateId: string | null
  runResult: { template: BasketTemplate; summary: TemplateRunSummary } | null
  loadedTemplateName: string | null
  onSave: () => Promise<void>
  onDelete: (template: BasketTemplate) => Promise<void>
  onLoad: (template: BasketTemplate) => void
  onConfirmRun: (template: BasketTemplate) => Promise<void>
  onToggleRunConfirm: (template: BasketTemplate, confirming: boolean) => void
  onCancelRunConfirm: () => void
}) {
  return (
    <div
      className="space-y-2 border-t border-line/70 pt-2"
      data-testid="basket-templates"
    >
      <h3 className="font-semibold text-text2">Basket templates</h3>
      <p className="text-text3">
        Templates save guarded Market limit-sell legs. Loading only fills modal fields; running previews then executes sequentially only after you confirm, stopping on the first failed leg.
      </p>
      {currentTemplateLegs && currentTemplateLegs.length > 0 && onSaveTemplate && (
        <div className="flex flex-wrap items-end gap-2">
          <label className="block min-w-[180px] flex-1">
            <span className="mb-1 block text-[11px] font-medium text-text2">
              Template name
            </span>
            <input
              type="text"
              aria-label="Basket template name"
              value={templateName}
              maxLength={48}
              disabled={savingTemplate || templateBusy}
              onChange={(event) => onTemplateNameChange(event.target.value)}
              placeholder="e.g. Evening case listing"
              className="h-8 w-full rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-purple/60 disabled:opacity-50"
            />
          </label>
          <Button
            variant="secondary"
            size="xs"
            disabled={
              !templateName.trim() ||
              savingTemplate ||
              templateBusy ||
              currentTemplateLegs.length === 0
            }
            loading={savingTemplate}
            onClick={() => void onSave()}
            leftIcon={<Save className="size-3" aria-hidden />}
          >
            Save template
          </Button>
          <span className="num text-text3">
            {currentTemplateLegs.length}/10 legs staged
          </span>
        </div>
      )}
      {(errorText || templateActionError) && (
        <p role="alert" className="text-loss">
          {errorText ?? templateActionError}
        </p>
      )}
      {loadedTemplateName && (
        <p role="status" data-testid="template-loaded-note" className="text-text2">
          Loaded “{loadedTemplateName}” into fields — review and confirm the modal action.
        </p>
      )}
      {templates.length === 0 ? (
        <p className="rounded-control border border-dashed border-line px-2 py-2 text-text3">
          No saved basket templates yet.
        </p>
      ) : (
        <ul className="space-y-1.5">
          {templates.map((template) => {
            const confirming = confirmTemplateId === template.id
            const running = runningTemplateId === template.id
            return (
              <li
                key={template.id}
                data-testid="basket-template"
                className="rounded-control border border-line bg-bg/50 p-2"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="min-w-0">
                    <p className="truncate font-semibold text-text">{template.name}</p>
                    <p className="num text-text3">
                      {template.legs.length} leg{template.legs.length === 1 ? '' : 's'} ·{' '}
                      {template.legs
                        .slice(0, 3)
                        .map(
                          (leg) =>
                            `${resolveSkuName(leg.sku, names)} ×${leg.qty} @ ${formatUsd(leg.price_cents)}`,
                        )
                        .join(' · ')}
                      {template.legs.length > 3 ? ' …' : ''}
                    </p>
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Button
                      variant="secondary"
                      size="xs"
                      disabled={templateBusy || running}
                      onClick={() => onLoad(template)}
                    >
                      Load template
                    </Button>
                    <Button
                      variant="secondary"
                      size="xs"
                      disabled={!onRunTemplate || templateBusy || running}
                      onClick={() => onToggleRunConfirm(template, confirming)}
                      leftIcon={<Play className="size-3" aria-hidden />}
                    >
                      Run template
                    </Button>
                    {onDeleteTemplate && (
                      <Button
                        variant="ghost"
                        size="xs"
                        aria-label={`Delete template ${template.name}`}
                        disabled={templateBusy || running}
                        onClick={() => void onDelete(template)}
                        leftIcon={<Trash2 className="size-3" aria-hidden />}
                      >
                        Delete
                      </Button>
                    )}
                  </div>
                </div>
                {confirming && (
                  <div
                    data-testid="template-confirm"
                    className="mt-2 space-y-1.5 rounded-control border border-warn/30 bg-warn/[0.06] p-2"
                  >
                    <p className="text-warn">
                      Run “{template.name}” sequentially? Each of {template.legs.length} leg
                      {template.legs.length === 1 ? '' : 's'} is previewed and then submitted as a live Market limit sell order; execution stops at the first failure and reports per-leg results.
                    </p>
                    <label className="flex items-center gap-1.5 text-text2">
                      <input
                        type="checkbox"
                        checked={confirmChecked}
                        onChange={(event) => onConfirmCheckedChange(event.target.checked)}
                        className="size-3.5 accent-lavender"
                      />
                      I reviewed the template and confirm sequential execution.
                    </label>
                    <div className="flex flex-wrap items-center gap-1.5">
                      <Button
                        variant="primary"
                        size="xs"
                        disabled={!confirmChecked || running || templateBusy}
                        loading={running}
                        onClick={() => void onConfirmRun(template)}
                      >
                        Confirm run template
                      </Button>
                      <Button
                        variant="ghost"
                        size="xs"
                        disabled={running}
                        onClick={onCancelRunConfirm}
                      >
                        Cancel run
                      </Button>
                    </div>
                  </div>
                )}
              </li>
            )
          })}
        </ul>
      )}
      {runResult && (
        <div
          role="status"
          data-testid="template-run-result"
          className="rounded-control border border-line bg-bg/50 p-2"
        >
          <p className="font-semibold text-text">
            Template “{runResult.template.name}”: executed {runResult.summary.executed} · failed{' '}
            {runResult.summary.failed} · skipped {runResult.summary.skipped}
          </p>
          <ul className="mt-1 space-y-0.5">
            {runResult.summary.details.map((detail, index) => (
              <li key={`${detail.sku}:${index}`} className="text-text2">
                <span>{resolveSkuName(detail.sku, names)}</span> · {detail.status}
                {detail.message ? ` — ${detail.message}` : ''}
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  )
}
