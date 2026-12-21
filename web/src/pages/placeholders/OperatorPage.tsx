import { useState } from 'react'
import { KeyRound, ShieldAlert, TerminalSquare, Trash2 } from 'lucide-react'

import { removeString, readString, writeString } from '../../lib/storage'
import { Button } from '../../components/ui/Button'
import { Badge } from '../../components/ui/Badge'
import { useToast } from '../../components/ui/ToastContext'

/**
 * Operator / Control Center placeholder. Detects an operator key stored in
 * sessionStorage (set from the profile picker or this page) and reserves the
 * operator workflows for the dedicated admin task.
 */
export function OperatorPage() {
  const [stored, setStored] = useState<string | null>(() => readString('vault_operator_key', 'session'))
  const [draft, setDraft] = useState('')
  const toast = useToast()

  const save = () => {
    const trimmed = draft.trim()
    if (!trimmed) {
      return
    }
    writeString('vault_operator_key', trimmed, 'session')
    setStored(trimmed)
    setDraft('')
    toast.success('Operator key stored for this tab session only.', 'Control Center')
  }

  const clear = () => {
    removeString('vault_operator_key', 'session')
    setStored(null)
    toast.info('Operator key removed from this tab.', 'Control Center')
  }

  return (
    <div className="mx-auto max-w-4xl px-4 py-10 lg:px-6">
      <section className="panel-surface relative overflow-hidden p-6 md:p-8">
        <div className="bg-grid pointer-events-none absolute inset-0 opacity-30" aria-hidden />
        <div className="relative">
          <div className="flex flex-wrap items-center gap-2">
            <span className="flex size-10 items-center justify-center rounded-xl border border-gold/35 bg-gold/10 text-gold">
              <TerminalSquare className="size-5" aria-hidden />
            </span>
            <Badge tone="gold">Operator only</Badge>
            {stored ? (
              <Badge tone="profit" dot>
                Operator key detected
              </Badge>
            ) : (
              <Badge tone="neutral">No operator key stored</Badge>
            )}
          </div>
          <h1 className="mt-4 font-display text-3xl font-bold tracking-tight">Control Center</h1>
          <p className="mt-2 max-w-2xl text-sm leading-relaxed text-text2">
            Operator tools — voucher code generator, profile retirement, world summary, audit and
            reset — require the <code className="num text-xs text-gold">Authorization: Bearer</code>{' '}
            operator key and live behind <code className="num text-xs text-gold">/api/operator/*</code>.
            This branded placeholder replaces the full Control Room UI until the admin task wires it.
          </p>

          {stored ? (
            <div className="mt-6 space-y-4">
              <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                {['Voucher codes', 'Profiles & retire', 'World summary', 'World reset'].map((item) => (
                  <div
                    key={item}
                    className="rounded-card border border-line bg-bg/45 px-3 py-3 text-xs text-text2"
                  >
                    <p className="font-display font-semibold text-text">{item}</p>
                    <p className="mt-1 text-[10px] leading-relaxed text-text3">
                      Operator API routes are registered; UI arrives with the operator task.
                    </p>
                  </div>
                ))}
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <span className="inline-flex items-center gap-1.5 text-[11px] text-text3">
                  <KeyRound className="size-3.5 text-gold" aria-hidden />
                  Key is held in sessionStorage for this tab only and is never displayed.
                </span>
                <Button
                  variant="danger"
                  size="sm"
                  onClick={clear}
                  leftIcon={<Trash2 className="size-3.5" />}
                >
                  Clear operator key
                </Button>
              </div>
            </div>
          ) : (
            <div className="mt-6 max-w-md space-y-3 rounded-card border border-warn/25 bg-warn/[0.05] p-4">
              <p className="flex items-center gap-2 text-xs text-warn">
                <ShieldAlert className="size-4" aria-hidden />
                Enter the operator key to enable the Control Center entry in your profile menu.
              </p>
              <label className="block">
                <span className="mb-1.5 block text-xs font-medium text-text2">Operator key</span>
                <input
                  type="password"
                  value={draft}
                  autoComplete="off"
                  onChange={(event) => setDraft(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === 'Enter') {
                      save()
                    }
                  }}
                  placeholder="Bearer token"
                  className="num h-10 w-full rounded-control border border-line bg-bg px-3 text-sm text-text outline-none focus:border-gold/60"
                />
              </label>
              <Button variant="primary" size="sm" onClick={save} disabled={!draft.trim()}>
                Store key for this tab
              </Button>
            </div>
          )}
        </div>
      </section>
    </div>
  )
}
