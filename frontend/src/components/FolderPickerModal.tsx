import { useEffect, useState } from 'react'
import { ArrowUp, X } from 'lucide-react'
import { api } from '../api'
import { useI18n } from '../i18n'
import type { BrowseResponse } from '../types'
import { MacFolderIcon } from './FinderView'

interface Props {
  open: boolean
  title: string
  initialPath?: string
  onSelect: (path: string) => void
  onClose: () => void
}

export function FolderPickerModal({ open, title, initialPath, onSelect, onClose }: Props) {
  const { t } = useI18n()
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
      setError(e instanceof Error ? e.message : t.errLoadFolder)
    } finally {
      setLoading(false)
    }
  }

  useEffect(() => {
    if (open) {
      void loadPath(initialPath || undefined)
    }
  }, [open, initialPath])

  if (!open) return null

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 backdrop-blur-sm p-4">
      <div className="w-full max-w-2xl rounded-2xl border border-black/10 bg-white shadow-2xl overflow-hidden text-[#1d1d1f]">
        <div className="flex items-center justify-between border-b border-[#e5e5ea] bg-[#fbfbfd] px-5 py-3.5">
          <div className="min-w-0">
            <h3 className="text-[15px] font-semibold text-[#1d1d1f] truncate">{title}</h3>
            <p className="text-[11px] text-[#86868b] font-mono mt-0.5 truncate max-w-lg">
              {data?.current ?? t.loading}
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1.5 text-[#86868b] hover:bg-black/5 hover:text-[#1d1d1f]"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4">
          <div className="flex items-center gap-2 mb-3">
            <button
              type="button"
              disabled={!data?.parent || loading}
              onClick={() => data?.parent && void loadPath(data.parent)}
              className="inline-flex items-center gap-1.5 rounded-lg border border-[#d1d1d6] bg-[#f5f5f7] px-3 py-1.5 text-xs text-[#1d1d1f] hover:bg-black/5 disabled:opacity-40"
            >
              <ArrowUp className="w-3.5 h-3.5" /> {t.parentFolder}
            </button>
            <button
              type="button"
              onClick={() => void loadPath(undefined)}
              className="rounded-lg border border-[#d1d1d6] bg-[#f5f5f7] px-3 py-1.5 text-xs text-[#1d1d1f] hover:bg-black/5"
            >
              {t.homeDirectory}
            </button>
          </div>

          {error && (
            <div className="mb-3 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-600">
              {error}
            </div>
          )}

          <div className="h-72 overflow-y-auto rounded-xl border border-[#e5e5ea] bg-white divide-y divide-[#f0f0f3]">
            {loading && (
              <div className="p-6 text-center text-xs text-[#86868b]">{t.browsingDirs}</div>
            )}
            {!loading && data?.directories.length === 0 && (
              <div className="p-6 text-center text-xs text-[#86868b]">{t.noSubfolders}</div>
            )}
            {!loading &&
              data?.directories.map((dir) => (
                <button
                  type="button"
                  key={dir.path}
                  onClick={() => void loadPath(dir.path)}
                  className="w-full flex items-center gap-2.5 px-4 py-2 text-left text-[13px] text-[#1d1d1f] hover:bg-[#007aff]/10 transition"
                >
                  <MacFolderIcon size={16} />
                  <span className="truncate">{dir.name}</span>
                </button>
              ))}
          </div>
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-[#e5e5ea] px-5 py-3 bg-[#fbfbfd]">
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg px-4 py-1.5 text-xs font-medium text-[#6e6e73] hover:bg-black/5 hover:text-[#1d1d1f]"
          >
            {t.cancel}
          </button>
          <button
            type="button"
            disabled={!data?.current}
            onClick={() => {
              if (data?.current) {
                onSelect(data.current)
                onClose()
              }
            }}
            className="rounded-lg bg-[#007aff] px-4 py-1.5 text-xs font-semibold text-white hover:bg-[#0063e1] disabled:opacity-40"
          >
            {t.selectThisFolder}
          </button>
        </div>
      </div>
    </div>
  )
}
