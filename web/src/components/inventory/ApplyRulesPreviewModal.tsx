import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { InlineError } from '../ui/States'
import type { ApplyRulesResponse } from '../../api/types'
import { instanceDisplayName, itemDisplayName, stackDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { pluralize } from '../../lib/format'

export function ApplyRulesPreviewModal({
  preview,
  applyError,
  applying,
  lockerName,
  skuNames,
  onClose,
  onConfirm,
}: {
  preview: ApplyRulesResponse | null
  applyError: unknown
  applying: boolean
  lockerName: (id: string | null | undefined) => string
  skuNames: Map<string, string>
  onClose: () => void
  onConfirm: () => void
}) {
  return (
      <Modal
        open={preview != null}
        onClose={onClose}
        title="Apply auto-file rules now"
        description="Dry-run preview of planned moves for existing inventory. Nothing moves until you confirm."
        size="lg"
        footer={
          <>
            <Button
              variant="ghost"
              onClick={onClose}
              disabled={applying}
            >
              Cancel
            </Button>
            <Button
              variant="primary"
              onClick={onConfirm}
              loading={applying}
              disabled={!preview || preview.moves.length === 0}
            >
              Apply {preview?.moves.length ?? 0} move
              {preview?.moves.length === 1 ? '' : 's'}
            </Button>
          </>
        }
      >
        {applyError != null && <InlineError error={applyError} />}
        {preview && preview.moves.length === 0 ? (
          <p className="rounded-card border border-dashed border-line px-4 py-8 text-center text-xs text-text3">
            Nothing to move — existing inventory already matches your rules (or no enabled rule
            matches these items).
          </p>
        ) : preview ? (
          <div className="space-y-2">
            <div className="flex flex-wrap items-center gap-2 text-xs">
              <Badge tone="lavender">{pluralize(preview.moves.length, 'planned move')}</Badge>
              <span className="num text-text3">
                {pluralize(preview.moved_instances, 'instance')} · {pluralize(preview.moved_stacks, 'stack row')}
              </span>
            </div>
            <div className="overflow-hidden rounded-card border border-line">
              <table className="w-full text-[11px]">
                <thead className="bg-raised/60 text-micro tracking-wide text-text3 uppercase">
                  <tr>
                    <th className="px-2 py-1.5 text-left font-medium">Item</th>
                    <th className="px-2 py-1.5 text-left font-medium">Kind</th>
                    <th className="px-2 py-1.5 text-left font-medium">From</th>
                    <th className="px-2 py-1.5 text-left font-medium">To locker</th>
                    <th className="px-2 py-1.5 text-left font-medium">Rule</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-line/70">
                  {preview.moves.map((move, index) => (
                    <tr key={`${move.kind}-${move.item_id}-${index}`}>
                      <td className="max-w-[220px] px-2 py-1.5">
                        <span
                          className="block truncate text-text"
                          title={`${itemDisplayName({ name: skuNames.get(move.sku), sku: move.sku })} · ${move.sku}`}
                        >
                          {itemDisplayName({ name: skuNames.get(move.sku), sku: move.sku })}
                        </span>
                        <span
                          className="num block truncate text-micro text-text3"
                          title={`${move.item_id.startsWith('stk_') ? 'Stack ID' : 'Instance ID'}: ${move.item_id}`}
                        >
                          {move.item_id.startsWith('stk_')
                            ? stackDisplayName(move.item_id)
                            : instanceDisplayName(move.item_id)}
                        </span>
                      </td>
                      <td className="px-2 py-1.5 text-text2 capitalize">{move.kind}</td>
                      <td className="px-2 py-1.5 text-text3">{lockerName(move.from_locker_id)}</td>
                      <td className="px-2 py-1.5 font-medium text-lavender">
                        {lockerName(move.to_locker_id)}
                      </td>
                      <td className="num px-2 py-1.5 text-text3">{move.rule_id}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        ) : null}
      </Modal>
  )
}
