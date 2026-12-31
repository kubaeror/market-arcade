import { useMemo, useState } from 'react'

import { errorMessage } from '../../api/client'
import {
  useOperatorPauseEconomy,
  useOperatorPopulationControl,
  useOperatorStepEconomy,
} from '../../hooks/operatorQueries'
import { formatQty, formatWorldTime, humanizeKey } from '../../lib/format'
import { useToast } from '../../components/ui/ToastContext'
import { CHART_COLORS, type MetricsQuery } from './economyHelpers'

export function useEconomyDashboard({
  operatorKey,
  metricsQuery,
  maxStepFallback = 240,
}: {
  operatorKey: string
  metricsQuery: MetricsQuery
  maxStepFallback?: number
}) {
  const toast = useToast()
  const pauseMutation = useOperatorPauseEconomy(operatorKey)
  const stepMutation = useOperatorStepEconomy(operatorKey)
  const populationMutation = useOperatorPopulationControl(operatorKey)

  const [pauseOpen, setPauseOpen] = useState(false)
  const [stepOpen, setStepOpen] = useState(false)
  const [stepInput, setStepInput] = useState('1')
  const [populationOpen, setPopulationOpen] = useState(false)
  const [populationMode, setPopulationMode] = useState<'seed' | 'scale'>('seed')
  const [populationStress, setPopulationStress] = useState(false)
  const [confirmText, setConfirmText] = useState('')
  const [controlError, setControlError] = useState<unknown>(null)
  const [lastWarning, setLastWarning] = useState<string | null>(null)

  const metrics = metricsQuery.data
  const controls = metrics?.controls
  const maxStep = controls?.max_step_ticks ?? maxStepFallback
  const stepValue = Number(stepInput)
  const stepValid = Number.isInteger(stepValue) && stepValue >= 1 && stepValue <= maxStep
  const expectedConfirm = populationMode === 'seed' ? 'SEED' : 'SCALE'
  const populationConfirmMatches = confirmText === expectedConfirm
  const busy = pauseMutation.isPending || stepMutation.isPending || populationMutation.isPending

  const statusSegments = useMemo(() => {
    if (!metrics) return []
    return Object.entries(metrics.population.agents.by_status)
      .filter(([, count]) => count > 0)
      .map(([status, count], index) => ({
        label: humanizeKey(status),
        value: count,
        color: CHART_COLORS[index % CHART_COLORS.length],
      }))
  }, [metrics])

  const venueBars = useMemo(() => {
    if (!metrics) return []
    const rows = Object.entries(metrics.venues.by_venue)
    const max = rows.reduce((best, [, activity]) => Math.max(best, activity.volume_cents), 0)
    return rows
      .slice()
      .sort((a, b) => b[1].volume_cents - a[1].volume_cents || a[0].localeCompare(b[0]))
      .map(([venue, activity]) => ({
        key: venue,
        label: humanizeKey(venue),
        ...activity,
        share: max > 0 ? Math.max(2, Math.round((activity.volume_cents / max) * 100)) : 0,
      }))
  }, [metrics])

  const openPauseDialog = () => {
    setControlError(null)
    setPauseOpen(true)
  }

  const confirmPause = () => {
    if (!controls) return
    const nextPaused = !controls.paused
    pauseMutation.mutate(
      { paused: nextPaused, confirm: nextPaused ? 'PAUSE' : 'RESUME' },
      {
        onSuccess: (data) => {
          setPauseOpen(false)
          setControlError(null)
          toast.success(
            nextPaused
              ? `World paused at revision ${data.revision}. Reads remain available; manual steps are enabled.`
              : `World resumed at revision ${data.revision}.`,
            nextPaused ? 'World paused' : 'World resumed',
          )
        },
        onError: (err) => {
          setControlError(err)
          toast.error(errorMessage(err), 'Pause control failed')
        },
      },
    )
  }

  const openStepDialog = () => {
    setControlError(null)
    setStepOpen(true)
  }

  const confirmStep = () => {
    if (!controls || !stepValid || !controls.paused || busy) return
    stepMutation.mutate(
      { ticks: stepValue, confirm: 'STEP' },
      {
        onSuccess: (data) => {
          setStepOpen(false)
          setControlError(null)
          toast.success(
            `Stepped ${formatQty(data.ticks)} ticks to ${formatWorldTime(data.world_time_ms)}.`,
            'Tick step applied',
          )
        },
        onError: (err) => {
          setControlError(err)
          toast.error(errorMessage(err), 'Step control failed')
        },
      },
    )
  }

  const openPopulationDialog = () => {
    setControlError(null)
    setConfirmText('')
    setPopulationOpen(true)
  }

  const confirmPopulation = () => {
    if (!populationConfirmMatches || busy) return
    populationMutation.mutate(
      {
        mode: populationMode,
        stress: populationMode === 'seed' ? populationStress : false,
        confirm: confirmText,
      },
      {
        onSuccess: (data) => {
          setPopulationOpen(false)
          setConfirmText('')
          setControlError(null)
          setLastWarning(data.warning)
          toast.success(
            `${humanizeKey(data.mode)} applied: ${formatQty(data.active_delta)} active agents added (${formatQty(data.active_agents_after)} active).`,
            'Population control applied',
          )
        },
        onError: (err) => {
          setControlError(err)
          toast.error(errorMessage(err), 'Population control failed')
        },
      },
    )
  }

  return {
    metricsQuery,
    metrics,
    controls,
    maxStep,
    pauseMutation,
    stepMutation,
    populationMutation,
    pauseOpen,
    setPauseOpen,
    stepOpen,
    setStepOpen,
    stepInput,
    setStepInput,
    stepValue,
    stepValid,
    populationOpen,
    setPopulationOpen,
    populationMode,
    setPopulationMode,
    populationStress,
    setPopulationStress,
    confirmText,
    setConfirmText,
    expectedConfirm,
    populationConfirmMatches,
    controlError,
    lastWarning,
    busy,
    statusSegments,
    venueBars,
    openPauseDialog,
    confirmPause,
    openStepDialog,
    confirmStep,
    openPopulationDialog,
    confirmPopulation,
  }
}

export type EconomyDashboardModel = ReturnType<typeof useEconomyDashboard>
