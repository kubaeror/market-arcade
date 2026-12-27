import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { InlineEmpty, InlineError } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import type { ApplyRulesResponse } from '../../api/types'
import { itemDisplayName } from '../../lib/skuDisplay'
import { shortRef } from '../../lib/actorLabels'
import { formatTechnicalIdTag } from '../../lib/exportSanitize'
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
          <InlineEmpty className="rounded-card border border-dashed border-line py-8">
            Nothing to move — existing inventory already matches your rules (or no enabled rule
            matches these items).
          </InlineEmpty>
        ) : preview ? (
          <div className="space-y-2">
            <div className="flex flex-wrap items-center gap-2 text-xs">
              <Badge tone="lavender">{pluralize(preview.moves.length, 'planned move')}</Badge>
              <span className="num text-text3">
                {pluralize(preview.moved_instances, 'instance')} · {pluralize(preview.moved_stacks, 'stack row')}
              </span>
            </div>
            <Table wrapperClassName="overflow-hidden rounded-card border border-line" compact>
              <THead className="bg-raised/60">
                <TR>
                  <TH className="px-2 py-1.5 font-medium">Item</TH>
                  <TH className="px-2 py-1.5 font-medium">Kind</TH>
                  <TH className="px-2 py-1.5 font-medium">From</TH>
                  <TH className="px-2 py-1.5 font-medium">To locker</TH>
                  <TH className="px-2 py-1.5 font-medium">Rule</TH>
                </TR>
              </THead>
              <TBody>
                {preview.moves.map((move, index) => (
                  <TR key={`${move.kind}-${move.item_id}-${index}`}>
                    <TD className="max-w-[220px] px-2 py-1.5">
                      <span
                        className="block truncate text-text"
                        title={`${itemDisplayName({ name: skuNames.get(move.sku), sku: move.sku })} · ${move.sku}`}
                      >
                        {itemDisplayName({ name: skuNames.get(move.sku), sku: move.sku })}
                      </span>
                      <span
                        className="num block truncate text-micro text-text3"
                        title={formatTechnicalIdTag(move.item_id)}
                      >
                        {move.item_id.startsWith('stk_')
                          ? `stack ${shortRef(move.item_id)}`
                          : `instance ${shortRef(move.item_id)}`}
                      </span>
                    </TD>
                    <TD className="px-2 py-1.5 text-text2 capitalize">{move.kind}</TD>
                    <TD className="px-2 py-1.5 text-text3">{lockerName(move.from_locker_id)}</TD>
                    <TD className="px-2 py-1.5 font-medium text-lavender">
                      {lockerName(move.to_locker_id)}
                    </TD>
                    <TD className="num px-2 py-1.5 text-text3">{move.rule_id}</TD>
                  </TR>
                ))}
              </TBody>
            </Table>
          </div>
        ) : null}
      </Modal>
  )
}
