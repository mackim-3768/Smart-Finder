import { useEffect, useState } from 'react'
import { Check, Eye, FolderOpen, Play, RefreshCw, Square, X } from 'lucide-react'
import { api, formatDateTime } from '../api'
import type { WatcherEvent, WatcherStatus } from '../types'

interface Props {
  profile: string
  defaultWatchDir: string
  defaultTargetRoot: string
  onNotify: (msg: string, tone?: 'info' | 'error') => void
  onOpenPicker: (which: 'watch' | 'watchTarget') => void
  watchDirOverride?: string
  targetRootOverride?: string
}

export function WatcherView({
  profile,
  defaultWatchDir,
  defaultTargetRoot,
  onNotify,
  onOpenPicker,
  watchDirOverride,
  targetRootOverride,
}: Props) {
  const [watchDir, setWatchDir] = useState(defaultWatchDir)
  const [targetRoot, setTargetRoot] = useState(defaultTargetRoot)
  const [autoMove, setAutoMove] = useState(false)
  const [status, setStatus] = useState<WatcherStatus | null>(null)
  const [events, setEvents] = useState<WatcherEvent[]>([])
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    if (watchDirOverride) setWatchDir(watchDirOverride)
  }, [watchDirOverride])

  useEffect(() => {
    if (targetRootOverride) setTargetRoot(targetRootOverride)
  }, [targetRootOverride])

  const refresh = async () => {
    try {
      const res = await api.watcherEvents(profile)
      setStatus(res.status)
      setEvents(res.events)
    } catch {
      // ignore polling error
    }
  }

  useEffect(() => {
    refresh()
    const timer = setInterval(refresh, 2500)
    return () => clearInterval(timer)
  }, [profile])

  const handleStart = async () => {
    setBusy(true)
    try {
      const st = await api.watcherStart({
        profile,
        watch_dir: watchDir,
        target_root: targetRoot,
        auto_move: autoMove,
      })
      setStatus(st)
      onNotify(`실시간 감시를 시작했습니다: ${watchDir}`)
    } catch (e) {
      onNotify(e instanceof Error ? e.message : '감시 시작 실패', 'error')
    } finally {
      setBusy(false)
    }
  }

  const handleStop = async () => {
    setBusy(true)
    try {
      const st = await api.watcherStop()
      setStatus(st)
      onNotify('실시간 감시를 중지했습니다.')
    } finally {
      setBusy(false)
    }
  }

  const handleApprove = async (eventId: string) => {
    setBusy(true)
    try {
      await api.watcherApprove(profile, eventId)
      onNotify('추천 위치로 안전하게 이동했습니다 (작업 이력에서 Undo 가능).')
      await refresh()
    } catch (e) {
      onNotify(e instanceof Error ? e.message : '이동 실패', 'error')
    } finally {
      setBusy(false)
    }
  }

  const handleDismiss = async (eventId: string) => {
    await api.watcherDismiss(profile, eventId)
    await refresh()
  }

  return (
    <div className="space-y-5">
      <div className="rounded-2xl border border-slate-800 bg-slate-900/70 p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 className="text-sm font-semibold text-white flex items-center gap-2">
              <Eye className="w-4 h-4 text-indigo-400" /> Downloads 실시간 자동 감시 (Watchdog)
            </h3>
            <p className="text-xs text-slate-400 mt-0.5">
              지정한 폴더에 새 파일이 들어올 때마다 로컬 AI가 즉시 내용을 분석해 최적 위치를 추천합니다.
            </p>
          </div>
          <span
            className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-xs font-semibold border ${
              status?.running
                ? 'border-emerald-500/40 bg-emerald-500/15 text-emerald-300'
                : 'border-slate-700 bg-slate-800 text-slate-400'
            }`}
          >
            <span
              className={`w-2 h-2 rounded-full ${
                status?.running ? 'bg-emerald-400 animate-pulse' : 'bg-slate-500'
              }`}
            />
            {status?.running ? '실시간 감시 중' : '감시 중지됨'}
          </span>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          <div>
            <label className="block text-[11px] text-slate-400 mb-1">감시할 폴더 (예: Downloads)</label>
            <div className="flex gap-1.5">
              <input
                value={watchDir}
                onChange={(e) => setWatchDir(e.target.value)}
                className="flex-1 rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-xs font-mono text-slate-100 focus:border-indigo-500 focus:outline-none"
              />
              <button
                onClick={() => onOpenPicker('watch')}
                className="rounded-xl border border-slate-700 bg-slate-800 px-2.5 text-slate-300 hover:bg-slate-700"
              >
                <FolderOpen className="w-4 h-4" />
              </button>
            </div>
          </div>

          <div>
            <label className="block text-[11px] text-slate-400 mb-1">정리 목적지 폴더 (Organized)</label>
            <div className="flex gap-1.5">
              <input
                value={targetRoot}
                onChange={(e) => setTargetRoot(e.target.value)}
                className="flex-1 rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-xs font-mono text-slate-100 focus:border-indigo-500 focus:outline-none"
              />
              <button
                onClick={() => onOpenPicker('watchTarget')}
                className="rounded-xl border border-slate-700 bg-slate-800 px-2.5 text-slate-300 hover:bg-slate-700"
              >
                <FolderOpen className="w-4 h-4" />
              </button>
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3 pt-2 border-t border-slate-800">
          <label className="inline-flex items-center gap-2 text-xs text-slate-300 cursor-pointer">
            <input
              type="checkbox"
              checked={autoMove}
              onChange={(e) => setAutoMove(e.target.checked)}
              className="rounded border-slate-600 bg-slate-900 text-indigo-500"
            />
            기준 점수 이상 파일은 승인 없이 자동 이동 (끄면 추천 대기열에 등록)
          </label>

          <div className="flex items-center gap-2">
            <button
              onClick={refresh}
              className="inline-flex items-center gap-1.5 rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-xs text-slate-300 hover:bg-slate-700"
            >
              <RefreshCw className="w-3.5 h-3.5" /> 새로고침
            </button>
            {status?.running ? (
              <button
                disabled={busy}
                onClick={handleStop}
                className="inline-flex items-center gap-1.5 rounded-xl bg-rose-600 px-4 py-2 text-xs font-semibold text-white hover:bg-rose-500"
              >
                <Square className="w-3.5 h-3.5" /> 감시 중지
              </button>
            ) : (
              <button
                disabled={busy || !watchDir || !targetRoot}
                onClick={handleStart}
                className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-40"
              >
                <Play className="w-3.5 h-3.5" /> 감시 시작
              </button>
            )}
          </div>
        </div>
      </div>

      {/* 유입 이벤트 큐 */}
      <div className="rounded-2xl border border-slate-800 bg-slate-900/70 overflow-hidden">
        <div className="border-b border-slate-800 px-5 py-3 flex items-center justify-between">
          <h4 className="text-xs font-semibold text-slate-200">
            실시간 감지 대기열 ({events.length}건)
          </h4>
        </div>

        {events.length === 0 ? (
          <div className="p-10 text-center text-xs text-slate-500">
            감지된 신규 파일이 아직 없습니다. 감시를 시작한 뒤 폴더에 파일을 추가해 보세요.
          </div>
        ) : (
          <div className="divide-y divide-slate-800/80">
            {events.map((evt) => (
              <div
                key={evt.event_id}
                className="flex flex-wrap items-center justify-between gap-3 px-5 py-3.5 text-xs"
              >
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="font-semibold text-white truncate">{evt.filename}</span>
                    <span className="rounded-full bg-indigo-500/15 border border-indigo-400/30 px-2 py-0.5 text-[10px] text-indigo-200">
                      {Math.round(evt.score)}점
                    </span>
                    <span className="text-[11px] text-slate-500">
                      {formatDateTime(evt.detected_at)}
                    </span>
                  </div>
                  <div className="text-indigo-300 mt-0.5 truncate">→ {evt.suggested_folder}</div>
                  <div className="text-[11px] text-slate-500 mt-0.5">{evt.reason}</div>
                </div>

                {evt.status === 'pending' ? (
                  <div className="flex items-center gap-1.5">
                    <button
                      disabled={busy}
                      onClick={() => handleApprove(evt.event_id)}
                      className="inline-flex items-center gap-1 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
                    >
                      <Check className="w-3.5 h-3.5" /> 추천 위치로 정리
                    </button>
                    <button
                      onClick={() => handleDismiss(evt.event_id)}
                      className="inline-flex items-center gap-1 rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1.5 text-xs text-slate-300 hover:bg-slate-700"
                    >
                      <X className="w-3.5 h-3.5" /> 무시
                    </button>
                  </div>
                ) : (
                  <span
                    className={`rounded-full px-2.5 py-1 text-[11px] font-medium ${
                      evt.status === 'approved' || evt.status === 'auto_moved'
                        ? 'bg-emerald-500/15 text-emerald-300'
                        : 'bg-slate-800 text-slate-400'
                    }`}
                  >
                    {evt.status === 'approved'
                      ? '정리 완료'
                      : evt.status === 'auto_moved'
                        ? '자동 정리됨'
                        : '무시됨'}
                  </span>
                )}
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  )
}
