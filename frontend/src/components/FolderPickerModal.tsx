import { useEffect, useState } from 'react'
import { ArrowUp, Folder, X } from 'lucide-react'
import { api } from '../api'
import type { BrowseResponse } from '../types'

interface Props {
  open: boolean
  title: string
  initialPath?: string
  onSelect: (path: string) => void
  onClose: () => void
}

export function FolderPickerModal({ open, title, initialPath, onSelect, onClose }: Props) {
  const [data, setData] = useState<BrowseResponse | null>(null)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const loadPath = async (target?: string) => {
    setLoading(true)
    setError(null)
    try {
      const res = await api.browse(target)
      setData(res)
    } catch (e) {
      setError(e instanceof Error ? e.message : '폴더를 불러올 수 없습니다.')
    } finally {
      setLoading(false)
    }
  }

  useEffect(() => {
    if (open) {
      loadPath(initialPath || undefined)
    }
  }, [open, initialPath])

  if (!open) return null

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-sm p-4">
      <div className="w-full max-w-2xl rounded-2xl border border-slate-800 bg-slate-900 shadow-2xl overflow-hidden">
        <div className="flex items-center justify-between border-b border-slate-800 px-5 py-4">
          <div>
            <h3 className="text-base font-semibold text-white">{title}</h3>
            <p className="text-xs text-slate-400 font-mono mt-0.5 truncate max-w-lg">
              {data?.current ?? '불러오는 중...'}
            </p>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-white"
          >
            <X className="w-5 h-5" />
          </button>
        </div>

        <div className="p-4">
          <div className="flex items-center gap-2 mb-3">
            <button
              disabled={!data?.parent || loading}
              onClick={() => data?.parent && loadPath(data.parent)}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800/80 px-3 py-1.5 text-xs text-slate-200 hover:bg-slate-700 disabled:opacity-40"
            >
              <ArrowUp className="w-3.5 h-3.5" /> 상위 폴더
            </button>
            <button
              onClick={() => loadPath(undefined)}
              className="rounded-lg border border-slate-700 bg-slate-800/80 px-3 py-1.5 text-xs text-slate-300 hover:bg-slate-700"
            >
              홈 디렉토리
            </button>
          </div>

          {error && (
            <div className="mb-3 rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
              {error}
            </div>
          )}

          <div className="h-72 overflow-y-auto rounded-xl border border-slate-800 bg-slate-950/60 divide-y divide-slate-800/60">
            {loading && (
              <div className="p-6 text-center text-sm text-slate-400">디렉토리 탐색 중...</div>
            )}
            {!loading && data?.directories.length === 0 && (
              <div className="p-6 text-center text-sm text-slate-500">하위 폴더가 없습니다.</div>
            )}
            {!loading &&
              data?.directories.map((dir) => (
                <button
                  key={dir.path}
                  onClick={() => loadPath(dir.path)}
                  className="w-full flex items-center gap-3 px-4 py-2.5 text-left text-sm text-slate-200 hover:bg-indigo-500/10 transition"
                >
                  <Folder className="w-4 h-4 text-indigo-400 shrink-0" />
                  <span className="truncate">{dir.name}</span>
                </button>
              ))}
          </div>
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-slate-800 px-5 py-3 bg-slate-900/90">
          <button
            onClick={onClose}
            className="rounded-lg px-4 py-2 text-xs font-medium text-slate-400 hover:text-white"
          >
            취소
          </button>
          <button
            disabled={!data?.current}
            onClick={() => {
              if (data?.current) {
                onSelect(data.current)
                onClose()
              }
            }}
            className="rounded-lg bg-indigo-600 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-40"
          >
            이 폴더 선택
          </button>
        </div>
      </div>
    </div>
  )
}
