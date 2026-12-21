import { useState } from 'react'
import { AlertTriangle, RotateCcw } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { useOperatorResetWorld } from '../../hooks/operatorQueries'
import { Button } from '../ui/Button'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'

export function ResetTab({
  operatorKey,
  world,
}: {
  operatorKey: string
  world: { revision: number; seed: number } | null
}) {
  const toast = useToast()
  const resetMutation = useOperatorResetWorld(operatorKey)
  const [confirmText, setConfirmText] = useState('')
  const [seedInput, setSeedInput] = useState('')
  const [error, setError] = useState<unknown>(null)

  const seedValid = seedInput.trim() === '' || /^\d+$/.test(seedInput.trim())
  const canReset = confirmText === 'RESET' && seedValid && !resetMutation.isPending

  const submit = () => {
    if (!canReset) return
    setError(null)
    const body: { confirm: string; seed?: number } = { confirm: confirmText }
    if (seedInput.trim() !== '') {
      body.seed = Number(seedInput.trim())
    }
    resetMutation.mutate(body, {
      onSuccess: (data) => {
        toast.success(
          `World reset complete — new seed ${data.seed}, revision ${data.revision}. Any active session was discarded.`,
          'World reset',
        )
        setConfirmText('')
        setSeedInput('')
      },
      onError: (err) => {
        setError(err)
        toast.error(errorMessage(err), 'World reset failed')
      },
    })
  }

  return (
    <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,420px)] lg:items-start">
      <section className="rounded-panel border border-loss/35 bg-loss/[0.045] p-4 lg:p-5">
        <div className="flex items-start gap-3">
          <span className="flex size-10 shrink-0 items-center justify-center rounded-xl border border-loss/35 bg-loss/10 text-loss">
            <AlertTriangle className="size-5" aria-hidden />
          </span>
          <div>
            <p className="micro-label text-loss">Danger zone · dev/test reset</p>
            <h2 className="mt-1 font-display text-lg font-bold text-text">Reset the entire world</h2>
            <p className="mt-1.5 text-xs leading-relaxed text-text2">
              This replaces the single persisted world snapshot with a brand-new world: fresh seed
              (unless supplied), empty profiles, codes, ledger and history, revision 1. Any active
              session is discarded immediately and all players return to the profile picker. This
              cannot be undone.
            </p>
            <ul className="mt-3 space-y-1 text-[11px] text-text3">
              <li>• Current world: revision {world?.revision ?? '—'} · seed {world?.seed ?? '—'}</li>
              <li>• Stored world state is cleared and replaced atomically.</li>
              <li>• You must type RESET exactly to enable the reset button.</li>
            </ul>
          </div>
        </div>
      </section>

      <section className="panel-surface overflow-hidden">
        <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-loss">
            <RotateCcw className="size-4" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-sm font-semibold text-text">Confirm world reset</h2>
            <p className="text-[11px] text-text3">Typed confirmation required</p>
          </div>
        </header>
        <div className="space-y-3 p-4">
          <label className="block">
            <span className="mb-1 block text-xs font-medium text-text2">
              Type <code className="num text-loss">RESET</code> to confirm
            </span>
            <input
              type="text"
              value={confirmText}
              onChange={(event) => setConfirmText(event.target.value)}
              autoComplete="off"
              spellCheck={false}
              placeholder="RESET"
              className="num h-10 w-full rounded-control border border-loss/35 bg-bg/70 px-3 text-sm tracking-[0.2em] text-text outline-none placeholder:text-text3 focus:border-loss/60"
            />
          </label>
          <label className="block">
            <span className="mb-1 block text-xs font-medium text-text2">
              Seed <span className="font-normal text-text3">(optional u64 — leave blank for a random seed)</span>
            </span>
            <input
              type="text"
              inputMode="numeric"
              value={seedInput}
              onChange={(event) => setSeedInput(event.target.value)}
              placeholder="e.g. 730"
              className="num h-10 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none placeholder:text-text3 focus:border-loss/50"
            />
            {!seedValid && (
              <span className="mt-1 block text-[11px] text-warn">Seed must be a non-negative whole number.</span>
            )}
          </label>
          {error != null && <InlineError error={error} />}
          <Button
            variant="danger"
            fullWidth
            onClick={submit}
            disabled={!canReset}
            loading={resetMutation.isPending}
            leftIcon={<RotateCcw className="size-4" />}
          >
            Reset world permanently
          </Button>
          <p className="text-center text-[10px] leading-relaxed text-text3">
            To keep the current world, leave this page without typing RESET.
          </p>
        </div>
      </section>
    </div>
  )
}
